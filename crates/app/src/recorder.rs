use crate::window_capture::WindowTarget;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_FPS: u32 = 60;

pub fn normalize_fps(fps: u32) -> u32 {
    fps.clamp(1, MAX_FPS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecorderSettings {
    pub output_dir: String,
    pub fps: u32,
    pub bitrate_mbps: u32,
    /// "vbr" (default) or "cbr".
    #[serde(default = "default_rate_control")]
    pub rate_control: String,
    pub encoder: String,
    #[serde(default = "default_output_resolution")]
    pub output_resolution: String,
    #[serde(default = "default_filename_template")]
    pub filename_template: String,
    #[serde(default = "default_start_stop_shortcut")]
    pub start_stop_shortcut: String,
    #[serde(default = "default_pause_resume_shortcut")]
    pub pause_resume_shortcut: String,
    #[serde(default = "default_audio_bitrate")]
    pub audio_bitrate_kbps: u32,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_draw_cursor")]
    pub draw_cursor: bool,
    #[serde(default = "default_screen_width")]
    pub screen_width: u32,
    #[serde(default = "default_screen_height")]
    pub screen_height: u32,
    #[serde(default)]
    pub capture_region: Option<CaptureRegion>,
    #[serde(skip)]
    pub capture_window: Option<WindowTarget>,
    #[serde(default)]
    pub microphone_muted: bool,
    #[serde(default)]
    pub system_audio_muted: bool,
    #[serde(default)]
    pub microphone_device_id: Option<String>,
    #[serde(default)]
    pub system_audio_device_id: Option<String>,
    #[serde(default = "default_microphone_gain")]
    pub microphone_gain_db: f32,
    #[serde(default = "default_system_gain")]
    pub system_audio_gain_db: f32,
}

impl Default for RecorderSettings {
    fn default() -> Self {
        let output = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        Self {
            output_dir: output.join("Videos").join("Kaptur").to_string_lossy().to_string(),
            fps: 30,
            bitrate_mbps: 5,
            rate_control: default_rate_control(),
            encoder: "auto_gpu".into(),
            output_resolution: default_output_resolution(),
            filename_template: default_filename_template(),
            start_stop_shortcut: default_start_stop_shortcut(),
            pause_resume_shortcut: default_pause_resume_shortcut(),
            audio_bitrate_kbps: default_audio_bitrate(),
            language: default_language(),
            draw_cursor: true,
            screen_width: 1920,
            screen_height: 1080,
            capture_region: None,
            capture_window: None,
            microphone_muted: false,
            system_audio_muted: false,
            microphone_device_id: None,
            system_audio_device_id: None,
            microphone_gain_db: 0.0,
            system_audio_gain_db: -6.0,
        }
    }
}

fn default_rate_control() -> String { "vbr".into() }
fn default_start_stop_shortcut() -> String { "F9".into() }
fn default_pause_resume_shortcut() -> String { "F10".into() }
fn default_draw_cursor() -> bool { true }
fn default_screen_width() -> u32 { 1920 }
fn default_screen_height() -> u32 { 1080 }
fn default_microphone_gain() -> f32 { 0.0 }
fn default_system_gain() -> f32 { -6.0 }
fn default_audio_bitrate() -> u32 { 96 }
fn default_language() -> String { "en".into() }
fn default_filename_template() -> String { "Kaptur_{date}_{time}".into() }
fn default_output_resolution() -> String { "1080p".into() }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoEncoderOption {
    pub id: &'static str,
    pub label: &'static str,
    pub codec: &'static str,
}

const VIDEO_ENCODER_OPTIONS: [VideoEncoderOption; 3] = [
    VideoEncoderOption { id: "auto_gpu", label: "Otomatis", codec: "H.264" },
    VideoEncoderOption { id: "h264_mf", label: "H.264", codec: "H.264" },
    VideoEncoderOption { id: "hevc_mf", label: "H.265 / HEVC", codec: "H.265 / HEVC" },
];

pub fn available_video_encoder_options() -> Vec<VideoEncoderOption> {
    VIDEO_ENCODER_OPTIONS.to_vec()
}

/// Converts legacy encoder selections to the native Media Foundation choices.
pub fn normalize_encoder_id(encoder: &str) -> &'static str {
    if encoder == "auto_gpu" { "auto_gpu" }
    else if encoder.starts_with("hevc_") || encoder == "libx265" { "hevc_mf" }
    else { "h264_mf" }
}

fn video_encoder_option(encoder: &str) -> Option<&'static VideoEncoderOption> {
    VIDEO_ENCODER_OPTIONS.iter().find(|option| option.id == encoder)
}

impl RecorderSettings {
    pub fn encoder_label(&self) -> &'static str {
        video_encoder_option(normalize_encoder_id(&self.encoder))
            .map(|option| option.label).unwrap_or("H.264")
    }
    pub fn codec_label(&self) -> &'static str {
        video_encoder_option(normalize_encoder_id(&self.encoder))
            .map(|option| option.codec).unwrap_or("H.264")
    }
}

#[cfg(any(windows, test))]
#[inline]
fn mix_audio_pcm_sample(microphone: i16, system: i16) -> i16 {
    // Combine inputs in floating point and use a smooth limiter. Hard i16
    // saturation here caused audible crackle whenever both sources peaked.
    const KNEE: f32 = 0.90;
    const CEILING: f32 = 0.985;
    let mixed = (microphone as f32 + system as f32) / 32_768.0;
    let magnitude = mixed.abs();
    let limited = if magnitude <= KNEE {
        mixed
    } else {
        let range = CEILING - KNEE;
        mixed.signum() * (KNEE + range * (1.0 - (-((magnitude - KNEE) / range)).exp())).min(CEILING)
    };
    (limited * i16::MAX as f32)
        .round()
        .clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

#[cfg(test)]
mod audio_mix_tests {
    use super::mix_audio_pcm_sample;

    #[test]
    fn opposing_channels_cancel_cleanly() {
        assert_eq!(mix_audio_pcm_sample(12_000, -12_000), 0);
    }

    #[test]
    fn combined_peaks_are_soft_limited_not_wrapped_or_hard_clipped() {
        let sample = mix_audio_pcm_sample(i16::MAX, i16::MAX);
        assert!(sample > 0);
        assert!(sample < i16::MAX);
        assert_eq!(mix_audio_pcm_sample(0, 0), 0);
    }
}

pub enum RecorderCommand { Start(RecorderSettings), Pause, Resume, Stop }
pub enum RecorderEvent {
    Started,
    Paused,
    Resumed,
    Stopped(PathBuf),
    Failed(String),
    AudioLevels { microphone: f32, system: f32 },
}

pub struct Worker;
impl Worker {
    pub fn start() -> (Sender<RecorderCommand>, Receiver<RecorderEvent>) {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        thread::Builder::new().name("kaptur-recorder".into())
            .spawn(move || worker_loop(command_rx, event_tx))
            .expect("failed to create the recorder thread");
        (command_tx, event_rx)
    }
}

fn worker_loop(rx: Receiver<RecorderCommand>, tx: Sender<RecorderEvent>) {
    let mut session: Option<NativeSession> = None;
    loop {
        let command = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                #[cfg(windows)]
                if let Some(active) = session.as_mut() {
                    if let Err(error) = active.check_alive() {
                        session = None;
                        let _ = tx.send(RecorderEvent::Failed(error));
                        continue;
                    }
                }
                #[cfg(windows)]
                if let Some(active) = session.as_ref() {
                    let (microphone, system) = active.take_audio_levels();
                    let _ = tx.send(RecorderEvent::AudioLevels { microphone, system });
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match command {
            RecorderCommand::Start(settings) => {
                if session.is_some() { continue; }
                match NativeSession::start(settings) {
                    Ok(new_session) => { session = Some(new_session); let _ = tx.send(RecorderEvent::Started); }
                    Err(error) => { let _ = tx.send(RecorderEvent::Failed(error)); }
                }
            }
            RecorderCommand::Pause => if let Some(active) = session.as_mut() {
                match active.pause() {
                    Ok(()) => { let _ = tx.send(RecorderEvent::Paused); }
                    Err(error) => { let _ = tx.send(RecorderEvent::Failed(error)); session = None; }
                }
            },
            RecorderCommand::Resume => if let Some(active) = session.as_mut() {
                match active.resume() {
                    Ok(()) => { let _ = tx.send(RecorderEvent::Resumed); }
                    Err(error) => { let _ = tx.send(RecorderEvent::Failed(error)); session = None; }
                }
            },
            RecorderCommand::Stop => if let Some(active) = session.take() {
                match active.finish() {
                    Ok(path) => { let _ = tx.send(RecorderEvent::Stopped(path)); }
                    Err(error) => { let _ = tx.send(RecorderEvent::Failed(error)); }
                }
            },
        }
    }
    if let Some(active) = session.take() { let _ = active.finish(); }
}

/// Caps the requested bitrate at what the output resolution and frame rate can
/// actually use. The ceiling is generous (0.50 bits/pixel with H.264, 0.35 with
/// HEVC, about 62 Mbps at 1080p60) so the user's bitrate is honoured in normal
/// use; it only trims absurd values, e.g. a huge bitrate on a tiny region.
/// The value is never raised above what the user asked for.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn effective_bitrate_bps(requested_bps: u32, width: u32, height: u32, fps: u32, hevc: bool) -> u32 {
    let bits_per_pixel = if hevc { 0.35 } else { 0.50 };
    let useful = (width as f64 * height as f64 * fps.max(1) as f64 * bits_per_pixel) as u64;
    let useful = useful.clamp(1_000_000, u32::MAX as u64) as u32;
    requested_bps.max(1_000_000).min(useful)
}

/// Crops a tightly packed BGRA frame, optionally scales it to `out_size`, and
/// writes it into `dst` bottom-to-top, the row order the native encoder's raw
/// buffer path expects. Works directly on BGRA bytes (resizing treats channels
/// independently) and reuses `dst`, so it avoids the per-pixel conversions and
/// allocations that made region/resized recording drop frames.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn crop_scale_flip_bgra(
    src: &[u8],
    src_width: u32,
    src_height: u32,
    crop: (u32, u32, u32, u32),
    out_size: (u32, u32),
    dst: &mut Vec<u8>,
) -> Result<(), String> {
    let (left, top, crop_width, crop_height) = crop;
    let (out_width, out_height) = out_size;
    if src.len() != src_width as usize * src_height as usize * 4 {
        return Err("Ukuran buffer frame tidak sesuai dengan dimensinya.".into());
    }
    if crop_width == 0 || crop_height == 0 || out_width == 0 || out_height == 0
        || left.saturating_add(crop_width) > src_width
        || top.saturating_add(crop_height) > src_height {
        return Err("Area crop berada di luar frame.".into());
    }
    let stride = src_width as usize * 4;
    let crop_row = crop_width as usize * 4;
    dst.clear();
    dst.reserve(out_width as usize * out_height as usize * 4);

    if (crop_width, crop_height) == (out_width, out_height) {
        for y in (0..crop_height as usize).rev() {
            let start = (top as usize + y) * stride + left as usize * 4;
            dst.extend_from_slice(&src[start..start + crop_row]);
        }
        return Ok(());
    }

    // Bilinear resample straight from the source rows (no intermediate crop
    // copy, no RGBA round-trip). ~10x faster than `image::imageops::resize`
    // with a Triangle filter, which is what made window and resized recordings
    // stutter.
    let out_row = out_width as usize * 4;
    dst.resize(out_row * out_height as usize, 0);
    let x_map = axis_map(crop_width, out_width);
    let y_map = axis_map(crop_height, out_height);
    // Separable: blend the two source rows vertically into `blended` (a plain
    // byte loop the compiler vectorises), then pick/blend horizontally.
    let mut blended = vec![0u8; crop_row];
    for (out_y, &(y0, y1, fy)) in y_map.iter().enumerate() {
        let row0_start = (top as usize + y0) * stride + left as usize * 4;
        let row1_start = (top as usize + y1) * stride + left as usize * 4;
        let row0 = &src[row0_start..row0_start + crop_row];
        let row1 = &src[row1_start..row1_start + crop_row];
        let weight_y = 256 - fy;
        for ((target, &upper), &lower) in blended.iter_mut().zip(row0.iter()).zip(row1.iter()) {
            *target = ((upper as u32 * weight_y + lower as u32 * fy) >> 8) as u8;
        }
        let dst_y = out_height as usize - 1 - out_y;
        let out_line = &mut dst[dst_y * out_row..(dst_y + 1) * out_row];
        for (pixel, &(x0, x1, fx)) in out_line.chunks_exact_mut(4).zip(x_map.iter()) {
            let weight_x = 256 - fx;
            let left_px = &blended[x0 * 4..x0 * 4 + 4];
            let right_px = &blended[x1 * 4..x1 * 4 + 4];
            for channel in 0..4 {
                pixel[channel] =
                    ((left_px[channel] as u32 * weight_x + right_px[channel] as u32 * fx) >> 8) as u8;
            }
        }
    }
    Ok(())
}

/// For every output position: the two neighbouring source indices and the
/// 0..=256 weight of the second one.
#[cfg_attr(not(windows), allow(dead_code))]
fn axis_map(source_len: u32, out_len: u32) -> Vec<(usize, usize, u32)> {
    let scale = source_len as f64 / out_len as f64;
    (0..out_len)
        .map(|index| {
            let position = ((index as f64 + 0.5) * scale - 0.5).max(0.0);
            let first = (position.floor() as u32).min(source_len - 1);
            let second = (first + 1).min(source_len - 1);
            let weight = (((position - first as f64) * 256.0).round() as u32).min(256);
            (first as usize, second as usize, weight)
        })
        .collect()
}

/// Snaps capture timestamps to a fixed frame grid so the file plays back as
/// steady `fps` video: frames that arrive faster than `fps` (144 Hz monitors)
/// are skipped, jittery frames are moved onto the next free slot instead of
/// being dropped, and idle periods stay as gaps (variable frame rate).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug)]
pub(crate) struct FramePacer {
    frame_duration: i64,
    base: Option<i64>,
    last_slot: i64,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl FramePacer {
    pub(crate) fn new(fps: u32) -> Self {
        Self { frame_duration: 10_000_000 / fps.max(1) as i64, base: None, last_slot: -1 }
    }

    /// Returns the grid slot for a frame captured at `timestamp` (100 ns units),
    /// or `None` when the frame should be skipped. Call `commit` once the frame
    /// was actually handed to the encoder.
    pub(crate) fn slot_for(&mut self, timestamp: i64) -> Option<i64> {
        let base = *self.base.get_or_insert(timestamp);
        let relative = (timestamp - base).max(0);
        let nominal = (relative + self.frame_duration / 2) / self.frame_duration;
        let slot = nominal.max(self.last_slot + 1);
        // More than two slots ahead of real time means the source is faster
        // than the target rate: skip instead of drifting.
        if slot - nominal > 1 { None } else { Some(slot) }
    }

    pub(crate) fn commit(&mut self, slot: i64) { self.last_slot = slot; }

    pub(crate) fn timestamp(&self, slot: i64) -> i64 { slot * self.frame_duration }
}

#[cfg(windows)]
mod native {
    use super::*;
    use kaptur_capture_audio::{AudioCapture, AudioDevice};
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
    use crate::sink_encoder::{SinkEncoder, SinkVideo};
    use windows_capture::encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType};
    use windows_capture::frame::Frame;
    use windows_capture::graphics_capture_api::InternalCaptureControl;
    use windows_capture::settings::{ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings};

    #[derive(Default)]
    struct PauseClock {
        paused_at: Option<Instant>,
        total_paused: Duration,
        has_paused: bool,
    }

    /// Video/audio sink. `Sink` (Media Foundation sink writer, quality VBR) is
    /// preferred; `Legacy` (windows-capture transcoder, constant bitrate) is kept
    /// as a fallback for machines where the sink writer cannot be configured.
    enum MediaEncoder {
        Sink(SinkEncoder),
        Legacy(VideoEncoder),
    }

    impl MediaEncoder {
        fn is_legacy(&self) -> bool { matches!(self, MediaEncoder::Legacy(_)) }

        fn send_audio(&mut self, pcm: &[u8]) -> Result<(), String> {
            match self {
                MediaEncoder::Sink(encoder) => encoder.send_audio_buffer(pcm),
                MediaEncoder::Legacy(encoder) => encoder.send_audio_buffer(pcm, 0).map_err(|error| error.to_string()),
            }
        }

        fn send_frame_buffer(&mut self, bgra_bottom_up: &[u8], timestamp: i64) -> Result<(), String> {
            match self {
                MediaEncoder::Sink(encoder) => encoder.send_frame_buffer(bgra_bottom_up, timestamp),
                MediaEncoder::Legacy(encoder) => encoder.send_frame_buffer(bgra_bottom_up, timestamp).map_err(|error| error.to_string()),
            }
        }

        fn finish(self) -> Result<(), String> {
            match self {
                MediaEncoder::Sink(encoder) => encoder.finish(),
                MediaEncoder::Legacy(encoder) => encoder.finish().map_err(|error| error.to_string()),
            }
        }
    }

    struct NativeFlags {
        path: PathBuf,
        fps: u32,
        bitrate: u32,
        audio_bitrate: u32,
        hevc: bool,
        cbr: bool,
        output_resolution: String,
        region: Option<CaptureRegion>,
        mic_rx: Option<Receiver<Vec<u8>>>,
        system_rx: Option<Receiver<Vec<u8>>>,
        pause_clock: Arc<Mutex<PauseClock>>,
        pcm_paused: Arc<AtomicBool>,
        error_slot: Arc<Mutex<Option<String>>>,
    }

    /// One captured frame travelling from the capture callback to the video
    /// worker. `timestamp` is already snapped to the output frame grid.
    struct FrameJob {
        data: Vec<u8>,
        width: u32,
        height: u32,
        timestamp: i64,
    }

    /// Crops/scales/flips frames and feeds the encoder on its own thread, so
    /// the Windows Graphics Capture callback only has to copy the GPU frame
    /// out and return. A slow encoder can no longer make the capture session
    /// drop frames and stutter.
    struct VideoPipeline {
        jobs: Option<mpsc::SyncSender<FrameJob>>,
        recycled: Receiver<Vec<u8>>,
        worker: Option<thread::JoinHandle<Result<(), String>>>,
    }

    impl VideoPipeline {
        fn start(
            encoder: Arc<Mutex<Option<MediaEncoder>>>,
            region: Option<CaptureRegion>,
            out_size: (u32, u32),
        ) -> Result<Self, String> {
            // 4 frames of slack (~66 ms at 60 FPS) absorbs encoder hiccups.
            let (jobs_tx, jobs_rx) = mpsc::sync_channel::<FrameJob>(4);
            let (recycle_tx, recycle_rx) = mpsc::channel::<Vec<u8>>();
            let worker = thread::Builder::new()
                .name("kaptur-video-encode".into())
                .spawn(move || video_worker(encoder, jobs_rx, recycle_tx, region, out_size))
                .map_err(|error| format!("Tidak dapat membuat thread encoder video: {error}"))?;
            Ok(Self { jobs: Some(jobs_tx), recycled: recycle_rx, worker: Some(worker) })
        }

        /// Waits until every queued frame is encoded and returns the worker result.
        fn finish(&mut self) -> Result<(), String> {
            self.jobs.take();
            match self.worker.take() {
                Some(worker) => worker
                    .join()
                    .map_err(|_| "Thread encoder video berhenti secara tidak terduga.".to_string())?,
                None => Ok(()),
            }
        }
    }

    fn video_worker(
        encoder: Arc<Mutex<Option<MediaEncoder>>>,
        jobs: Receiver<FrameJob>,
        recycle: Sender<Vec<u8>>,
        region: Option<CaptureRegion>,
        out_size: (u32, u32),
    ) -> Result<(), String> {
        let mut out_buffer: Vec<u8> = Vec::new();
        while let Ok(job) = jobs.recv() {
            let (left, top, crop_width, crop_height) = region
                .map(|region| (region.x, region.y, region.width, region.height))
                .unwrap_or((0, 0, job.width, job.height));
            if crop_width < 2 || crop_height < 2
                || left.saturating_add(crop_width) > job.width
                || top.saturating_add(crop_height) > job.height {
                return Err("Area rekam berada di luar frame monitor.".into());
            }
            crop_scale_flip_bgra(
                &job.data,
                job.width,
                job.height,
                (left, top, crop_width, crop_height),
                out_size,
                &mut out_buffer,
            )?;
            let timestamp = job.timestamp;
            let _ = recycle.send(job.data);
            let mut guard = encoder.lock().map_err(|_| "Kunci encoder native rusak.".to_string())?;
            guard
                .as_mut()
                .ok_or_else(|| "Encoder native sudah ditutup.".to_string())?
                .send_frame_buffer(&out_buffer, timestamp)
                .map_err(|error| format!("Gagal mengirim frame ke encoder: {error}"))?;
        }
        Ok(())
    }

    struct NativeRecordingHandler {
        encoder: Arc<Mutex<Option<MediaEncoder>>>,
        path: PathBuf,
        fps: u32,
        bitrate: u32,
        audio_bitrate: u32,
        hevc: bool,
        cbr: bool,
        output_resolution: String,
        region: Option<CaptureRegion>,
        pause_clock: Arc<Mutex<PauseClock>>,
        mic_rx: Option<Receiver<Vec<u8>>>,
        system_rx: Option<Receiver<Vec<u8>>>,
        pcm_paused: Arc<AtomicBool>,
        audio_mixer: Option<AudioMixer>,
        scratch: Vec<u8>,
        error_slot: Arc<Mutex<Option<String>>>,
        /// Output size, fixed on the first frame from the real captured size.
        out_size: Option<(u32, u32)>,
        /// Only set for the sink writer. The legacy encoder is fed inline.
        pipeline: Option<VideoPipeline>,
        legacy_encoder: bool,
        pacer: FramePacer,
    }

    struct AudioMixer {
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<Result<(), String>>>,
    }

    impl AudioMixer {
        fn start(
            encoder: Arc<Mutex<Option<MediaEncoder>>>,
            microphone: Option<Receiver<Vec<u8>>>,
            system: Option<Receiver<Vec<u8>>>,
            paused: Arc<AtomicBool>,
        ) -> Result<Self, String> {
            if microphone.is_none() && system.is_none() {
                return Ok(Self { stop: Arc::new(AtomicBool::new(false)), worker: None });
            }
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let worker = thread::Builder::new()
                .name("kaptur-native-audio-mixer".into())
                .spawn(move || audio_mix_loop(encoder, microphone, system, paused, worker_stop))
                .map_err(|error| format!("Tidak dapat membuat thread audio mixer native: {error}"))?;
            Ok(Self { stop, worker: Some(worker) })
        }

        fn stop(&mut self) -> Result<(), String> {
            self.stop.store(true, Ordering::Release);
            if let Some(worker) = self.worker.take() {
                worker.join().map_err(|_| "Thread audio mixer berhenti secara tidak terduga.".to_string())??;
            }
            Ok(())
        }
    }

    impl Drop for AudioMixer {
        fn drop(&mut self) { let _ = self.stop(); }
    }

    fn drain_pcm(receiver: &Receiver<Vec<u8>>, queue: &mut VecDeque<i16>) -> bool {
        loop {
            match receiver.try_recv() {
                Ok(packet) => {
                    for sample in packet.chunks_exact(2) {
                        queue.push_back(i16::from_le_bytes([sample[0], sample[1]]));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn append_pcm_samples(samples: impl Iterator<Item = i16>, output: &mut Vec<u8>) {
        for sample in samples {
            output.extend_from_slice(&sample.to_le_bytes());
        }
    }

    fn send_audio_chunk(
        encoder: &Arc<Mutex<Option<MediaEncoder>>>,
        output: &[u8],
    ) -> Result<(), String> {
        if output.is_empty() { return Ok(()); }
        let mut guard = encoder.lock().map_err(|_| "Kunci encoder native rusak.".to_string())?;
        let encoder = guard.as_mut().ok_or_else(|| "Encoder native sudah ditutup.".to_string())?;
        encoder.send_audio(output)
            .map_err(|error| format!("Gagal mengirim audio PCM ke encoder: {error}"))
    }

    fn audio_mix_loop(
        encoder: Arc<Mutex<Option<MediaEncoder>>>,
        microphone: Option<Receiver<Vec<u8>>>,
        system: Option<Receiver<Vec<u8>>>,
        paused: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) -> Result<(), String> {
        const CHUNK_SAMPLES: usize = 960; // 10 ms of 48 kHz interleaved stereo PCM.
        const MAX_QUEUED_SAMPLES: usize = 48_000 * 2 * 2;
        let has_microphone = microphone.is_some();
        let has_system = system.is_some();
        let mut microphone_open = has_microphone;
        let mut system_open = has_system;
        let mut microphone_queue = VecDeque::<i16>::new();
        let mut system_queue = VecDeque::<i16>::new();
        let mut output = Vec::with_capacity(CHUNK_SAMPLES * 2);

        loop {
            if paused.load(Ordering::Acquire) {
                microphone_queue.clear();
                system_queue.clear();
                thread::sleep(Duration::from_millis(4));
                if stop.load(Ordering::Acquire) { break; }
                continue;
            }

            if let Some(receiver) = microphone.as_ref() {
                if microphone_open {
                    microphone_open = drain_pcm(receiver, &mut microphone_queue);
                }
            }
            if let Some(receiver) = system.as_ref() {
                if system_open {
                    system_open = drain_pcm(receiver, &mut system_queue);
                }
            }

            let mut sent_any = false;
            if has_microphone && has_system {
                let available = microphone_queue.len().min(system_queue.len()) & !1;
                let to_send = if stop.load(Ordering::Acquire) { available } else { available / CHUNK_SAMPLES * CHUNK_SAMPLES };
                if to_send > 0 {
                    output.clear();
                    for _ in 0..to_send {
                        let mic = microphone_queue.pop_front().unwrap_or_default();
                        let sys = system_queue.pop_front().unwrap_or_default();
                        output.extend_from_slice(&mix_audio_pcm_sample(mic, sys).to_le_bytes());
                    }
                    send_audio_chunk(&encoder, &output)?;
                    sent_any = true;
                }
            } else if has_microphone {
                let available = microphone_queue.len() & !1;
                let to_send = if stop.load(Ordering::Acquire) { available } else { available / CHUNK_SAMPLES * CHUNK_SAMPLES };
                if to_send > 0 {
                    output.clear();
                    append_pcm_samples(microphone_queue.drain(..to_send), &mut output);
                    send_audio_chunk(&encoder, &output)?;
                    sent_any = true;
                }
            } else if has_system {
                let available = system_queue.len() & !1;
                let to_send = if stop.load(Ordering::Acquire) { available } else { available / CHUNK_SAMPLES * CHUNK_SAMPLES };
                if to_send > 0 {
                    output.clear();
                    append_pcm_samples(system_queue.drain(..to_send), &mut output);
                    send_audio_chunk(&encoder, &output)?;
                    sent_any = true;
                }
            }

            // If capture workers disconnect, finish the common samples still queued.
            if (!microphone_open && !system_open) || stop.load(Ordering::Acquire) {
                if has_microphone && has_system {
                    let available = microphone_queue.len().min(system_queue.len()) & !1;
                    if available > 0 {
                        output.clear();
                        for _ in 0..available {
                            let mic = microphone_queue.pop_front().unwrap_or_default();
                            let sys = system_queue.pop_front().unwrap_or_default();
                            output.extend_from_slice(&mix_audio_pcm_sample(mic, sys).to_le_bytes());
                        }
                        send_audio_chunk(&encoder, &output)?;
                    }
                }
                break;
            }

            // Bound latency if one endpoint temporarily delivers larger packets.
            while microphone_queue.len() > MAX_QUEUED_SAMPLES { microphone_queue.pop_front(); }
            while system_queue.len() > MAX_QUEUED_SAMPLES { system_queue.pop_front(); }
            if !sent_any { thread::sleep(Duration::from_millis(2)); }
        }
        Ok(())
    }

    impl GraphicsCaptureApiHandler for NativeRecordingHandler {
        type Flags = NativeFlags;
        type Error = String;

        fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
            let flags = context.flags;
            // The encoder is created on the first frame: the real size of the
            // captured window/monitor is only known then (a window's
            // GetWindowRect size differs from what WGC delivers, and a
            // mismatch forced a CPU rescale of every frame).
            Ok(Self {
                encoder: Arc::new(Mutex::new(None)),
                path: flags.path,
                fps: flags.fps.max(1),
                bitrate: flags.bitrate,
                audio_bitrate: flags.audio_bitrate,
                hevc: flags.hevc,
                cbr: flags.cbr,
                output_resolution: flags.output_resolution,
                region: flags.region,
                pause_clock: flags.pause_clock,
                mic_rx: flags.mic_rx,
                system_rx: flags.system_rx,
                pcm_paused: flags.pcm_paused,
                audio_mixer: None,
                scratch: Vec::new(),
                error_slot: flags.error_slot,
                out_size: None,
                pipeline: None,
                legacy_encoder: false,
                pacer: FramePacer::new(flags.fps),
            })
        }

        fn on_frame_arrived(&mut self, frame: &mut Frame, _control: InternalCaptureControl) -> Result<(), Self::Error> {
            let result = self.handle_frame(frame);
            if let Err(error) = &result {
                if let Ok(mut slot) = self.error_slot.lock() {
                    slot.get_or_insert_with(|| error.clone());
                }
            }
            result
        }

        fn on_closed(&mut self) -> Result<(), Self::Error> {
            Err("Sumber capture ditutup sebelum perekaman selesai.".into())
        }
    }

    impl NativeRecordingHandler {
        /// Creates the encoder, its video worker and the audio pump once the
        /// first frame reveals the real source size.
        fn start_pipeline(&mut self, source_width: u32, source_height: u32) -> Result<(), String> {
            let (base_width, base_height) = self.region
                .map(|region| (region.width, region.height))
                .unwrap_or((source_width, source_height));
            let (width, height) = output_dimensions(base_width, base_height, &self.output_resolution);
            let video_bitrate = effective_bitrate_bps(self.bitrate, width, height, self.fps, self.hevc);
            let audio_enabled = self.mic_rx.is_some() || self.system_rx.is_some();

            // Preferred: Media Foundation sink writer with bounded VBR.
            // Set KAPTUR_LEGACY_ENCODER=1 to force the old constant-bitrate path.
            let sink = if std::env::var_os("KAPTUR_LEGACY_ENCODER").is_some() {
                Err("dinonaktifkan oleh KAPTUR_LEGACY_ENCODER".to_string())
            } else {
                SinkEncoder::new(
                    &self.path,
                    SinkVideo { width, height, fps: self.fps, max_bitrate_bps: video_bitrate, hevc: self.hevc, cbr: self.cbr },
                    if audio_enabled { Some(self.audio_bitrate) } else { None },
                )
            };
            let encoder = match sink {
                Ok(sink) => MediaEncoder::Sink(sink),
                Err(sink_error) => {
                    eprintln!("Sink writer tidak dapat dipakai, memakai encoder lama: {sink_error}");
                    let _ = fs::remove_file(&self.path);
                    let video_settings = VideoSettingsBuilder::new(width, height)
                        .bitrate(video_bitrate)
                        .frame_rate(self.fps)
                        .sub_type(if self.hevc { VideoSettingsSubType::HEVC } else { VideoSettingsSubType::H264 });
                    let audio_settings = AudioSettingsBuilder::new()
                        .bitrate(self.audio_bitrate.clamp(96_000, 320_000))
                        .channel_count(2)
                        .sample_rate(48_000)
                        .bit_per_sample(16)
                        .disabled(!audio_enabled);
                    MediaEncoder::Legacy(VideoEncoder::new(
                        video_settings,
                        audio_settings,
                        ContainerSettingsBuilder::new(),
                        &self.path,
                    ).map_err(|error| format!("Encoder gagal membuat MP4: {error}"))?)
                }
            };
            self.legacy_encoder = encoder.is_legacy();
            self.out_size = Some((width, height));
            if let Ok(mut guard) = self.encoder.lock() {
                *guard = Some(encoder);
            }
            if !self.legacy_encoder {
                self.pipeline = Some(VideoPipeline::start(Arc::clone(&self.encoder), self.region, (width, height))?);
            }

            // Start the independent audio pump together with the video. Drop
            // packets gathered during Media Foundation initialization so that
            // the audio stream does not begin noticeably before the video.
            if self.mic_rx.is_some() || self.system_rx.is_some() {
                if let Some(receiver) = self.mic_rx.as_ref() {
                    while receiver.try_recv().is_ok() {}
                }
                if let Some(receiver) = self.system_rx.as_ref() {
                    while receiver.try_recv().is_ok() {}
                }
                self.audio_mixer = Some(AudioMixer::start(
                    Arc::clone(&self.encoder),
                    self.mic_rx.take(),
                    self.system_rx.take(),
                    Arc::clone(&self.pcm_paused),
                )?);
            }
            Ok(())
        }

        fn handle_frame(&mut self, frame: &mut Frame) -> Result<(), String> {
            let pause = self.pause_clock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let paused = pause.paused_at.is_some();
            let paused_total = pause.total_paused;
            let has_paused = pause.has_paused;
            drop(pause);

            if paused {
                return Ok(());
            }

            if self.out_size.is_none() {
                self.start_pipeline(frame.width(), frame.height())?;
            }
            let (out_width, out_height) = self.out_size.unwrap_or((frame.width(), frame.height()));

            let timestamp = frame.timestamp().map_err(|error| error.to_string())?.Duration;
            let paused_ticks = (paused_total.as_nanos() / 100) as i64;
            // Keep the original capture clock; each encoder path derives its
            // own origin from the first frame it receives.
            let adjusted_timestamp = timestamp.saturating_sub(paused_ticks).max(0);

            if self.legacy_encoder {
                if self.region.is_none() && frame.width() == out_width && frame.height() == out_height && !has_paused {
                    let mut encoder = self.encoder.lock().map_err(|_| "Kunci encoder native rusak.".to_string())?;
                    return match encoder.as_mut().ok_or_else(|| "Encoder native sudah ditutup.".to_string())? {
                        MediaEncoder::Legacy(encoder) => encoder
                            .send_frame(frame)
                            .map_err(|error| format!("Gagal mengirim frame Direct3D ke encoder: {error}")),
                        MediaEncoder::Sink(_) => Err("Encoder sink tidak menerima frame Direct3D.".into()),
                    };
                }
                return self.send_legacy_buffer(frame, adjusted_timestamp);
            }

            // Skip surplus frames (e.g. 144 Hz source, 60 FPS target) before
            // paying for the GPU read-back.
            let Some(slot) = self.pacer.slot_for(adjusted_timestamp) else { return Ok(()) };

            let width = frame.width();
            let height = frame.height();
            let expected = width as usize * height as usize * 4;
            let buffer = frame.buffer().map_err(|error| error.to_string())?;
            let source = buffer.as_nopadding_buffer(&mut self.scratch);
            if source.len() != expected {
                return Err(format!("Buffer frame tidak valid: {} byte; ekspektasi {expected}.", source.len()));
            }
            let Some(pipeline) = self.pipeline.as_ref() else {
                return Err("Pipeline video belum siap.".into());
            };
            let mut data = pipeline.recycled.try_recv().unwrap_or_default();
            data.clear();
            data.extend_from_slice(source);
            let job = FrameJob { data, width, height, timestamp: self.pacer.timestamp(slot) };
            match pipeline.jobs.as_ref().map(|jobs| jobs.try_send(job)) {
                Some(Ok(())) => {
                    self.pacer.commit(slot);
                    Ok(())
                }
                // Encoder is behind: drop this frame, keep capturing.
                Some(Err(mpsc::TrySendError::Full(_))) => Ok(()),
                Some(Err(mpsc::TrySendError::Disconnected(_))) | None => {
                    Err("Thread encoder video berhenti.".into())
                }
            }
        }

        /// Legacy encoder only: crop/scale on the capture thread as before.
        fn send_legacy_buffer(&mut self, frame: &mut Frame, timestamp: i64) -> Result<(), String> {
            let source_width = frame.width();
            let source_height = frame.height();
            let expected = source_width as usize * source_height as usize * 4;
            let buffer = frame.buffer().map_err(|error| error.to_string())?;
            let source = buffer.as_nopadding_buffer(&mut self.scratch);
            if source.len() != expected {
                return Err(format!("Buffer frame tidak valid: {} byte; ekspektasi {expected}.", source.len()));
            }
            let (left, top, crop_width, crop_height) = self.region
                .map(|region| (region.x, region.y, region.width, region.height))
                .unwrap_or((0, 0, source_width, source_height));
            if crop_width < 2 || crop_height < 2
                || left.saturating_add(crop_width) > source_width
                || top.saturating_add(crop_height) > source_height {
                return Err("Area rekam berada di luar frame monitor.".into());
            }
            let out_size = self.out_size.unwrap_or((crop_width, crop_height));
            let mut out_buffer = Vec::new();
            crop_scale_flip_bgra(source, source_width, source_height, (left, top, crop_width, crop_height), out_size, &mut out_buffer)?;
            let mut encoder = self.encoder.lock().map_err(|_| "Kunci encoder native rusak.".to_string())?;
            encoder.as_mut().ok_or_else(|| "Encoder native sudah ditutup.".to_string())?
                .send_frame_buffer(&out_buffer, timestamp)
                .map_err(|error| format!("Gagal mengirim frame ke encoder: {error}"))
        }

        fn finish_encoder(&mut self) -> Result<(), String> {
            let mut errors = Vec::new();
            // Drain queued video frames first, then audio, then close the file.
            if let Some(mut pipeline) = self.pipeline.take() {
                if let Err(error) = pipeline.finish() { errors.push(error); }
            }
            if let Some(mut mixer) = self.audio_mixer.take() {
                if let Err(error) = mixer.stop() { errors.push(error); }
            }
            let encoder = match self.encoder.lock() {
                Ok(mut guard) => guard.take(),
                Err(_) => {
                    errors.push("Kunci encoder native rusak.".to_string());
                    None
                }
            };
            if let Some(encoder) = encoder {
                if let Err(error) = encoder.finish() {
                    errors.push(format!("Gagal finalisasi MP4 native: {error}"));
                }
            }
            if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
        }
    }

    pub(super) struct NativeSession {
        final_path: PathBuf,
        capture: Option<CaptureControl<NativeRecordingHandler, String>>,
        microphone_capture: Option<AudioCapture>,
        system_audio_capture: Option<AudioCapture>,
        pause_clock: Arc<Mutex<PauseClock>>,
        pcm_paused: Arc<AtomicBool>,
        error_slot: Arc<Mutex<Option<String>>>,
    }

    impl NativeSession {
        pub fn start(mut settings: RecorderSettings) -> Result<Self, String> {
            settings.fps = normalize_fps(settings.fps);
            settings.encoder = normalize_encoder_id(&settings.encoder).into();
            if !matches!(settings.output_resolution.as_str(), "source" | "1080p" | "720p") {
                return Err("Pilihan resolusi keluaran tidak dikenal.".into());
            }

            let (item_is_window, source_width, source_height, region) = if let Some(window) = settings.capture_window.as_ref() {
                validate_window_target(window)?;
                (true, window.width, window.height, None)
            } else {
                let monitor = windows_capture::monitor::Monitor::primary()
                    .map_err(|error| format!("Tidak dapat menemukan monitor utama: {error}"))?;
                let width = monitor.width().map_err(|error| error.to_string())?;
                let height = monitor.height().map_err(|error| error.to_string())?;
                (false, width, height, settings.capture_region)
            };
            if source_width < 64 || source_height < 64 { return Err("Resolusi sumber capture terlalu kecil.".into()); }
            if let Some(region) = region {
                if region.width < 64 || region.height < 64
                    || region.x.saturating_add(region.width) > source_width
                    || region.y.saturating_add(region.height) > source_height {
                    return Err("Area capture berada di luar batas monitor. Pilih area kembali.".into());
                }
            }

            let output_dir = PathBuf::from(&settings.output_dir);
            fs::create_dir_all(&output_dir).map_err(|error| format!("Tidak bisa membuat folder output: {error}"))?;
            let now = chrono::Local::now();
            let stem = expand_filename_template(&settings.filename_template, &now);
            let mut final_path = output_dir.join(format!("{stem}.mp4"));
            let mut suffix = 2_u32;
            while final_path.exists() {
                final_path = output_dir.join(format!("{stem}_{suffix}.mp4"));
                suffix = suffix.saturating_add(1);
            }

            let pcm_paused = Arc::new(AtomicBool::new(false));
            let mut microphone_capture = None;
            let mut mic_rx = None;
            if !settings.microphone_muted {
                let (capture, receiver) = AudioCapture::start_pcm_with_pause_flag(
                    AudioDevice::Microphone { endpoint_id: settings.microphone_device_id.clone() },
                    settings.microphone_gain_db,
                    Arc::clone(&pcm_paused),
                ).map_err(|error| format!("Capture mikrofon gagal: {error}"))?;
                microphone_capture = Some(capture);
                mic_rx = Some(receiver);
            }

            let mut system_audio_capture = None;
            let mut system_rx = None;
            if !settings.system_audio_muted {
                let (capture, receiver) = AudioCapture::start_pcm_with_pause_flag(
                    AudioDevice::SystemLoopback { endpoint_id: settings.system_audio_device_id.clone() },
                    settings.system_audio_gain_db,
                    Arc::clone(&pcm_paused),
                ).map_err(|error| format!("Capture suara sistem gagal: {error}"))?;
                system_audio_capture = Some(capture);
                system_rx = Some(receiver);
            }

            let pause_clock = Arc::new(Mutex::new(PauseClock::default()));
            let error_slot = Arc::new(Mutex::new(None::<String>));
            let flags = NativeFlags {
                path: final_path.clone(), fps: settings.fps,
                bitrate: settings.bitrate_mbps.saturating_mul(1_000_000),
                audio_bitrate: settings.audio_bitrate_kbps.saturating_mul(1_000),
                hevc: settings.encoder == "hevc_mf",
                cbr: settings.rate_control == "cbr",
                output_resolution: settings.output_resolution.clone(), region,
                mic_rx, system_rx, pause_clock: Arc::clone(&pause_clock),
                pcm_paused: Arc::clone(&pcm_paused),
                error_slot: Arc::clone(&error_slot),
            };
            let cursor = if settings.draw_cursor { CursorCaptureSettings::WithCursor } else { CursorCaptureSettings::WithoutCursor };
            let capture = if item_is_window {
                let target = settings.capture_window.as_ref().expect("window source selected");
                let window = windows_capture::window::Window::from_raw_hwnd(target.hwnd as *mut c_void);
                let native_settings = Settings::new(
                    window, cursor, DrawBorderSettings::WithoutBorder,
                    SecondaryWindowSettings::Default, MinimumUpdateIntervalSettings::Default,
                    DirtyRegionSettings::Default, ColorFormat::Bgra8, flags,
                );
                NativeRecordingHandler::start_free_threaded(native_settings)
            } else {
                let monitor = windows_capture::monitor::Monitor::primary()
                    .map_err(|error| format!("Tidak dapat membuka monitor utama: {error}"))?;
                let native_settings = Settings::new(
                    monitor, cursor, DrawBorderSettings::WithoutBorder,
                    SecondaryWindowSettings::Default, MinimumUpdateIntervalSettings::Default,
                    DirtyRegionSettings::Default, ColorFormat::Bgra8, flags,
                );
                NativeRecordingHandler::start_free_threaded(native_settings)
            }.map_err(|error| {
                let _ = fs::remove_file(&final_path);
                format!("Perekaman native gagal dimulai: {error}")
            })?;

            Ok(Self { final_path, capture: Some(capture), microphone_capture, system_audio_capture, pause_clock, pcm_paused, error_slot })
        }

        pub fn check_alive(&self) -> Result<(), String> {
            if self.capture.as_ref().map(|capture| capture.is_finished()).unwrap_or(true) {
                let detail = self.error_slot.lock().ok().and_then(|mut slot| slot.take());
                return Err(match detail {
                    Some(detail) => format!("Perekaman berhenti: {detail}"),
                    None => "Sesi Windows Graphics Capture berhenti sebelum tombol Stop ditekan.".into(),
                });
            }
            if self.microphone_capture.as_ref().map(AudioCapture::is_finished).unwrap_or(false) {
                return Err("Thread capture mikrofon berhenti.".into());
            }
            if self.system_audio_capture.as_ref().map(AudioCapture::is_finished).unwrap_or(false) {
                return Err("Thread capture suara sistem berhenti.".into());
            }
            Ok(())
        }

        pub fn pause(&mut self) -> Result<(), String> {
            let mut clock = self.pause_clock.lock().map_err(|_| "Status pause recorder rusak.".to_string())?;
            if clock.paused_at.is_none() {
                clock.paused_at = Some(Instant::now());
                self.pcm_paused.store(true, Ordering::Release);
            }
            Ok(())
        }

        pub fn resume(&mut self) -> Result<(), String> {
            let mut clock = self.pause_clock.lock().map_err(|_| "Status pause recorder rusak.".to_string())?;
            if let Some(start) = clock.paused_at.take() {
                clock.total_paused = clock.total_paused.saturating_add(start.elapsed());
                clock.has_paused = true;
                self.pcm_paused.store(false, Ordering::Release);
            }
            Ok(())
        }

        pub fn take_audio_levels(&self) -> (f32, f32) {
            (
                self.microphone_capture.as_ref().map(AudioCapture::take_peak).unwrap_or(0.0),
                self.system_audio_capture.as_ref().map(AudioCapture::take_peak).unwrap_or(0.0),
            )
        }

        pub fn finish(mut self) -> Result<PathBuf, String> {
            self.finalize()?;
            Ok(self.final_path.clone())
        }

        fn finalize(&mut self) -> Result<(), String> {
            // Preserve the last queued audio samples when stopping an active
            // recording; when already paused, keep the mixer in discard mode.
            let was_paused = self.pause_clock.lock()
                .map(|clock| clock.paused_at.is_some())
                .unwrap_or(true);
            self.pcm_paused.store(was_paused, Ordering::Release);
            let mut errors = Vec::new();
            if let Some(mut capture) = self.microphone_capture.take() {
                if let Err(error) = capture.stop() { errors.push(error); }
            }
            if let Some(mut capture) = self.system_audio_capture.take() {
                if let Err(error) = capture.stop() { errors.push(error); }
            }
            if let Some(capture) = self.capture.take() {
                let callback = capture.callback();
                let stop_result = if capture.is_finished() { capture.wait() } else { capture.stop() };
                if let Err(error) = stop_result { errors.push(format!("Capture stop: {error}")); }
                // windows-capture protects its callback with parking_lot::Mutex.
                // Unlike std::sync::Mutex, parking_lot::Mutex::lock() returns the
                // guard directly and does not return a Result or poison on panic.
                let mut handler = callback.lock();
                if let Err(error) = handler.finish_encoder() {
                    errors.push(error);
                }
            }
            if !errors.is_empty() { return Err(errors.join("\n")); }
            if !self.final_path.exists() {
                return Err("Encoder tidak menghasilkan file MP4.".into());
            }
            Ok(())
        }
    }

    impl Drop for NativeSession {
        fn drop(&mut self) { let _ = self.finalize(); }
    }

    fn output_dimensions(width: u32, height: u32, selection: &str) -> (u32, u32) {
        let max_width = match selection { "1080p" => 1920, "720p" => 1280, _ => width };
        let scale = (max_width as f64 / width as f64).min(1.0);
        let out_width = ((width as f64 * scale).round() as u32).max(2) & !1;
        let out_height = ((height as f64 * scale).round() as u32).max(2) & !1;
        (out_width, out_height)
    }

    fn validate_window_target(window: &WindowTarget) -> Result<(), String> {
        if window.hwnd == 0 || window.width < 64 || window.height < 64 || window.title.trim().is_empty() {
            return Err("Jendela target tidak valid. Pilih ulang jendela yang ingin direkam.".into());
        }
        Ok(())
    }

    fn expand_filename_template(template: &str, now: &chrono::DateTime<chrono::Local>) -> String {
        let date = now.format("%Y%m%d").to_string();
        let time = now.format("%H%M%S_%3f").to_string();
        let expanded = template
            .replace("{date}", &date)
            .replace("{time}", &time)
            .replace("{tanggal}", &date)
            .replace("{jam}", &time);
        let sanitized = expanded.chars().map(|character| {
            if character.is_control() || "<>:/\\|?*".contains(character) { '_' } else { character }
        }).collect::<String>();
        let mut stem = sanitized.trim_matches(|character| character == '.' || character == ' ').to_string();
        if stem.is_empty() { stem = format!("Kaptur_{date}_{time}"); }
        let device_name = stem.split('.').next().unwrap_or_default().to_ascii_uppercase();
        if matches!(device_name.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9") { stem.insert(0, '_'); }
        stem
    }

    pub(super) fn probe_encoder(encoder: &str) -> Result<(), String> {
        let known = encoder == "auto_gpu"
            || encoder == "h264_mf"
            || encoder == "hevc_mf"
            || encoder.starts_with("h264_")
            || encoder.starts_with("hevc_")
            || matches!(encoder, "av1_amf" | "av1_nvenc" | "av1_qsv" | "libx264" | "libx265");
        if known {
            Ok(())
        } else {
            Err("Pilihan encoder tidak dikenal.".into())
        }
    }
}

#[cfg(windows)]
use native::NativeSession;
#[cfg(windows)]
pub fn probe_encoder(encoder: &str) -> Result<(), String> { native::probe_encoder(encoder) }

#[cfg(not(windows))]
struct NativeSession;
#[cfg(not(windows))]
impl NativeSession {
    fn start(_settings: RecorderSettings) -> Result<Self, String> { Err("Perekaman native Kaptur hanya tersedia pada Windows 10/11.".into()) }
    fn pause(&mut self) -> Result<(), String> { Err("Perekaman Windows tidak tersedia.".into()) }
    fn resume(&mut self) -> Result<(), String> { Err("Perekaman Windows tidak tersedia.".into()) }
    fn finish(self) -> Result<PathBuf, String> { Err("Perekaman Windows tidak tersedia.".into()) }
}
#[cfg(not(windows))]
pub fn probe_encoder(_encoder: &str) -> Result<(), String> { Ok(()) }


#[cfg(test)]
mod tests {
    use super::{crop_scale_flip_bgra, effective_bitrate_bps, normalize_encoder_id, normalize_fps, FramePacer, RecorderSettings};

    #[test]
    fn fps_is_clamped_to_supported_range() {
        assert_eq!(normalize_fps(0), 1);
        assert_eq!(normalize_fps(144), 60);
    }

    #[test]
    fn new_install_defaults_to_english_language() {
        assert_eq!(RecorderSettings::default().language, "en");
    }

    #[test]
    fn older_settings_without_language_default_to_english() {
        let previous_settings = r#"
            output_dir = "Videos/Kaptur"
            fps = 30
            bitrate_mbps = 5
            encoder = "auto_gpu"
        "#;
        let settings: RecorderSettings = toml::from_str(previous_settings)
            .expect("previous settings should remain backward compatible");
        assert_eq!(settings.language, "en");
        assert_eq!(settings.rate_control, "vbr");
    }

    #[test]
    fn old_encoder_names_migrate_to_media_foundation() {
        assert_eq!(normalize_encoder_id("auto_gpu"), "auto_gpu");
        assert_eq!(normalize_encoder_id("hevc_amf"), "hevc_mf");
        assert_eq!(normalize_encoder_id("h264_nvenc"), "h264_mf");
    }

    #[test]
    fn bitrate_is_never_raised_and_small_outputs_are_capped() {
        // Full-screen 1080p60 keeps a high requested bitrate.
        assert_eq!(effective_bitrate_bps(60_000_000, 1920, 1080, 60, false), 60_000_000);
        // A tiny region does not get a full-screen bitrate.
        assert!(effective_bitrate_bps(60_000_000, 800, 600, 30, false) < 15_000_000);
        // HEVC needs fewer bits than H.264 for the same pixels.
        assert!(effective_bitrate_bps(100_000_000, 1920, 1080, 60, true) < effective_bitrate_bps(100_000_000, 1920, 1080, 60, false));
        // Never above the request, never below 1 Mbps.
        assert_eq!(effective_bitrate_bps(2_000_000, 1920, 1080, 60, false), 2_000_000);
        assert_eq!(effective_bitrate_bps(100, 64, 64, 1, false), 1_000_000);
    }

    fn numbered_frame(width: u32, height: u32) -> Vec<u8> {
        (0..width * height).flat_map(|i| [i as u8, 0, 0, 255]).collect()
    }

    #[test]
    fn crop_without_scaling_flips_rows() {
        let src = numbered_frame(4, 3); // pixel i holds value i in the first byte
        let mut out = Vec::new();
        crop_scale_flip_bgra(&src, 4, 3, (1, 1, 2, 2), (2, 2), &mut out).unwrap();
        // Source rows 1..3, columns 1..3 are [5,6] and [9,10]; flipped => [9,10],[5,6].
        let firsts: Vec<u8> = out.chunks_exact(4).map(|p| p[0]).collect();
        assert_eq!(firsts, vec![9, 10, 5, 6]);
    }

    #[test]
    fn scaling_produces_requested_size_and_rejects_bad_crop() {
        let src = numbered_frame(8, 8);
        let mut out = Vec::new();
        crop_scale_flip_bgra(&src, 8, 8, (0, 0, 8, 8), (4, 4), &mut out).unwrap();
        assert_eq!(out.len(), 4 * 4 * 4);
        assert!(crop_scale_flip_bgra(&src, 8, 8, (6, 6, 4, 4), (4, 4), &mut out).is_err());
    }

    #[test]
    fn scaler_keeps_flat_colour_and_flips_rows() {
        // 8x8 frame: top half red-ish (b=10), bottom half (b=200).
        let mut src = Vec::new();
        for y in 0..8u32 {
            for _ in 0..8 {
                src.extend_from_slice(&[if y < 4 { 10 } else { 200 }, 50, 60, 255]);
            }
        }
        let mut out = Vec::new();
        crop_scale_flip_bgra(&src, 8, 8, (0, 0, 8, 8), (6, 6), &mut out).unwrap();
        assert_eq!(out.len(), 6 * 6 * 4);
        // Bottom-up: first output row comes from the bottom of the source.
        assert_eq!(out[0], 200);
        assert_eq!(out[(5 * 6) * 4], 10);
        assert!(out.chunks_exact(4).all(|p| p[1] == 50 && p[2] == 60 && p[3] == 255));
    }

    #[test]
    fn pacer_turns_144hz_into_about_60fps_without_drift() {
        let mut pacer = FramePacer::new(60);
        let step = 10_000_000 / 144;
        let mut accepted = 0;
        let mut last_ts = -1;
        for i in 0..1440 {
            if let Some(slot) = pacer.slot_for(i * step) {
                pacer.commit(slot);
                let ts = pacer.timestamp(slot);
                assert!(ts > last_ts, "timestamps must strictly increase");
                last_ts = ts;
                accepted += 1;
            }
        }
        // 10 seconds of 144 Hz input -> ~600 frames at 60 FPS.
        assert!((590..=610).contains(&accepted), "accepted {accepted}");
    }

    #[test]
    fn pacer_smooths_jitter_and_keeps_every_frame_at_60hz() {
        let mut pacer = FramePacer::new(60);
        let step = 10_000_000 / 60;
        let mut accepted = 0;
        for i in 0..600i64 {
            // +-3 ms of timestamp jitter.
            let jitter = if i % 2 == 0 { 30_000 } else { -30_000 };
            if let Some(slot) = pacer.slot_for((i * step + jitter).max(0)) {
                pacer.commit(slot);
                accepted += 1;
            }
        }
        assert!(accepted >= 598, "accepted {accepted}");
    }

    #[test]
    fn pacer_leaves_idle_gaps_untouched() {
        let mut pacer = FramePacer::new(30);
        let first = pacer.slot_for(0).unwrap();
        pacer.commit(first);
        let later = pacer.slot_for(30_000_000).unwrap(); // 3 s later
        assert!((pacer.timestamp(later) - 30_000_000).abs() < 333_334);
    }
}
