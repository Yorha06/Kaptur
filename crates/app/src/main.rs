#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod area_overlay;
mod countdown_overlay;
mod global_hotkeys;
mod localization;
mod preview;
mod recorder;
#[cfg(windows)]
mod sink_encoder;
mod saved_overlay;
#[cfg(windows)]
mod single_instance;
mod system_stats;
mod window_capture;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};
use kaptur_capture_audio::{enumerate_devices, AudioCapture, AudioDevice, AudioEndpoint};
use preview::{PreviewFrame, PreviewService};
use recorder::{
    normalize_fps, CaptureRegion, RecorderCommand, RecorderEvent, RecorderSettings, Worker,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use system_stats::SystemStats;
use window_capture::WindowTarget;

// Exact dark palette from ui/kaptur-ui.html.
const BG: Color32 = Color32::from_rgb(31, 37, 44);
const SURFACE: Color32 = Color32::from_rgb(40, 48, 57);
const SURFACE2: Color32 = Color32::from_rgb(49, 59, 70);
const LINE: Color32 = Color32::from_rgb(58, 70, 83);
const TEXT: Color32 = Color32::from_rgb(232, 237, 242);
const MUTED: Color32 = Color32::from_rgb(154, 168, 182);
const ACCENT: Color32 = Color32::from_rgb(108, 184, 230);
const ACCENT_INK: Color32 = Color32::from_rgb(15, 26, 36);
const REC: Color32 = Color32::from_rgb(217, 48, 54);
const REC_DOT: Color32 = Color32::from_rgb(240, 87, 92);
const OK: Color32 = Color32::from_rgb(91, 196, 138);
const WARN: Color32 = Color32::from_rgb(232, 176, 74);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Record,
    Library,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UiState {
    Idle,
    Starting,
    Recording,
    Paused,
    Stopping,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceMode {
    Full,
    Window,
    Region,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShortcutAction {
    StartStop,
    PauseResume,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ParsedShortcut {
    key: egui::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

#[derive(Clone)]
struct RecordingFile {
    path: PathBuf,
    size: u64,
    modified: String,
    duration: RecordingDuration,
}

#[derive(Clone)]
enum RecordingDuration {
    Pending,
    Available(Duration),
    Unavailable(String),
}

struct ActiveCountdown {
    started_at: Instant,
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for ActiveCountdown {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct KapturApp {
    page: Page,
    settings: RecorderSettings,
    command_tx: Sender<RecorderCommand>,
    event_rx: Receiver<RecorderEvent>,
    state: UiState,
    state_label: String,
    error: Option<String>,
    elapsed_base: Duration,
    running_since: Option<Instant>,
    final_file: Option<PathBuf>,
    logo_texture: egui::TextureHandle,
    files: Vec<RecordingFile>,
    thumbnail_tx: Sender<PathBuf>,
    thumbnail_rx: Receiver<(PathBuf, Option<Vec<u8>>)>,
    thumbnail_textures: HashMap<PathBuf, egui::TextureHandle>,
    thumbnail_attempted: HashSet<PathBuf>,
    duration_tx: Sender<PathBuf>,
    duration_rx: Receiver<(PathBuf, Result<Duration, String>)>,
    duration_attempted: HashSet<PathBuf>,

    source_mode: SourceMode,
    selected_region: Option<CaptureRegion>,
    selected_window: Option<WindowTarget>,
    available_windows: Vec<WindowTarget>,
    window_list_error: Option<String>,
    area_select_rx: Option<Receiver<Result<Option<CaptureRegion>, String>>>,
    area_selecting: bool,
    screen_width: u32,
    screen_height: u32,
    preview_tx: std::sync::mpsc::SyncSender<PreviewFrame>,
    preview_rx: Receiver<PreviewFrame>,
    preview_service: Option<PreviewService>,
    preview_texture: Option<egui::TextureHandle>,
    preview_message: Option<String>,
    preview_started_at: Instant,
    preview_last_frame_at: Option<Instant>,
    preview_retry_at: Option<Instant>,
    preview_retry_attempt: u32,
    preview_has_frame: bool,
    show_cursor: bool,

    bitrate_text: String,
    encoder_ui: String,
    encoder_options: Vec<recorder::VideoEncoderOption>,
    system_stats: SystemStats,
    microphone_level: f32,
    system_audio_level: f32,
    microphone_devices: Vec<AudioEndpoint>,
    system_audio_devices: Vec<AudioEndpoint>,
    audio_device_error: Option<String>,
    microphone_monitor: Option<AudioCapture>,
    system_audio_monitor: Option<AudioCapture>,
    audio_monitor_selection: Option<(Option<String>, Option<String>)>,
    audio_monitor_error: Option<String>,
    shortcut_capture: Option<ShortcutAction>,
    shortcut_capture_message: Option<String>,
    global_hotkeys: Option<global_hotkeys::GlobalHotkeys>,
    countdown: Option<ActiveCountdown>,
    toast_on_next_stop: bool,
}

impl KapturApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let mut settings = load_settings();
        settings.encoder = recorder::normalize_encoder_id(&settings.encoder).to_owned();
        let (microphone_devices, system_audio_devices, audio_device_error) =
            match enumerate_devices() {
                Ok(devices) => (devices.microphones, devices.outputs, None),
                Err(error) => (Vec::new(), Vec::new(), Some(error)),
            };
        let initial_cursor = settings.draw_cursor;
        let (screen_width, screen_height) = preview::primary_screen_size();
        let (available_windows, window_list_error) = match window_capture::enumerate_windows() {
            Ok(windows) => (windows, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        settings.screen_width = screen_width;
        settings.screen_height = screen_height;
        let selected_region = settings.capture_region.filter(|region| {
            region.width >= 64
                && region.height >= 64
                && region.x.saturating_add(region.width) <= screen_width
                && region.y.saturating_add(region.height) <= screen_height
        });
        settings.capture_region = selected_region;
        let (preview_tx, preview_rx) = std::sync::mpsc::sync_channel(1);
        let (worker, event_rx) = Worker::start();
        let (global_hotkeys, hotkey_start_error) =
            match global_hotkeys::GlobalHotkeys::start(cc.egui_ctx.clone()) {
                Ok(hotkeys) => (Some(hotkeys), None),
                Err(error) => (None, Some(error)),
            };
        let (thumbnail_tx, thumbnail_rx) = start_thumbnail_worker();
        let (duration_tx, duration_rx) = start_duration_worker();
        let encoder_ui = settings.encoder.clone();
        let encoder_options = recorder::available_video_encoder_options();
        let startup_error = hotkey_start_error;
        let logo_image = embedded_logo_image();
        let logo_texture = cc.egui_ctx.load_texture(
            "kaptur-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [logo_image.width() as usize, logo_image.height() as usize],
                logo_image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let system_stats = SystemStats::new(&settings.output_dir);
        let initial_state_label = localization::text(&settings.language, "Siap merekam").to_owned();
        let mut app = Self {
            page: Page::Record,
            bitrate_text: settings.bitrate_mbps.to_string(),
            settings,
            command_tx: worker,
            event_rx,
            state: UiState::Idle,
            state_label: initial_state_label,
            error: startup_error,
            elapsed_base: Duration::ZERO,
            running_since: None,
            final_file: None,
            logo_texture,
            files: Vec::new(),
            thumbnail_tx,
            thumbnail_rx,
            thumbnail_textures: HashMap::new(),
            thumbnail_attempted: HashSet::new(),
            duration_tx,
            duration_rx,
            duration_attempted: HashSet::new(),
            source_mode: SourceMode::Full,
            selected_region,
            selected_window: None,
            available_windows,
            window_list_error,
            area_select_rx: None,
            area_selecting: false,
            screen_width,
            screen_height,
            preview_tx,
            preview_rx,
            preview_service: None,
            preview_texture: None,
            preview_message: None,
            preview_started_at: Instant::now(),
            preview_last_frame_at: None,
            preview_retry_at: None,
            preview_retry_attempt: 0,
            preview_has_frame: false,
            show_cursor: initial_cursor,
            encoder_ui,
            encoder_options,
            system_stats,
            microphone_level: 0.0,
            system_audio_level: 0.0,
            microphone_devices,
            system_audio_devices,
            audio_device_error,
            microphone_monitor: None,
            system_audio_monitor: None,
            audio_monitor_selection: None,
            audio_monitor_error: None,
            shortcut_capture: None,
            shortcut_capture_message: None,
            global_hotkeys,
            countdown: None,
            toast_on_next_stop: false,
        };
        app.start_preview_service();
        app.refresh_files();
        app
    }


    fn poll_preview(&mut self, ctx: &egui::Context) {
        let mut newest = None;
        while let Ok(frame) = self.preview_rx.try_recv() {
            newest = Some(frame);
        }
        if let Some(frame) = newest {
            // Frames are live capture output; no placeholder texture is shown.
            let image = egui::ColorImage::from_rgb([frame.width, frame.height], &frame.pixels);
            if let Some(texture) = self.preview_texture.as_mut() {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.preview_texture = Some(ctx.load_texture(
                    "kaptur-live-desktop-preview",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            self.preview_has_frame = true;
            self.preview_last_frame_at = Some(Instant::now());
            self.preview_message = None;
            self.preview_retry_attempt = 0;
            self.preview_retry_at = None;
        }

        let (running, diagnostic) = if let Some(service) = self.preview_service.as_mut() {
            let running = service.is_running();
            if !running {
                service.join_diagnostics_after_exit();
            }
            (running, service.take_error())
        } else {
            (false, None)
        };

        let last_frame_at = self
            .preview_last_frame_at
            .unwrap_or(self.preview_started_at);
        let stale = running && last_frame_at.elapsed() > Duration::from_secs(5);

        if (!running || stale) && self.preview_service.is_some() {
            // A stale preview must never remain on screen as if it were live.
            // Drop stops the native Windows Graphics Capture session.
            self.preview_service.take();
            self.preview_has_frame = false;
            self.preview_last_frame_at = None;
            self.preview_texture = None;
            let detail = diagnostic.filter(|value| !value.trim().is_empty());
            let source_name = match (self.settings.language == "en", self.source_mode) {
                (true, SourceMode::Window) => "window",
                (true, SourceMode::Region) => "region",
                (true, SourceMode::Full) => "desktop",
                (false, SourceMode::Window) => "jendela",
                (false, SourceMode::Region) => "area",
                (false, SourceMode::Full) => "desktop",
            };
            let english = self.settings.language == "en";
            self.preview_message = Some(match (stale, detail) {
                (true, Some(detail)) if english => format!("Preview stopped updating frames: {detail}"),
                (true, Some(detail)) => format!("Preview berhenti memperbarui frame: {detail}"),
                (true, None) if english => "Preview has not received a new frame for 5 seconds. Retrying automatically.".into(),
                (true, None) => "Preview tidak menerima frame baru selama 5 detik. Mencoba ulang otomatis.".into(),
                (false, Some(detail)) if english => format!("Preview for the {source_name} failed: {detail}"),
                (false, Some(detail)) => format!("Preview {source_name} gagal: {detail}"),
                (false, None) if english => format!("The {source_name} preview process stopped unexpectedly. Check the target and Windows session."),
                (false, None) => format!("Proses preview {source_name} berhenti sebelum waktunya. Periksa target dan sesi Windows."),
            });
            self.schedule_preview_retry();
        } else if !self.preview_has_frame
            && self.preview_started_at.elapsed() > Duration::from_secs(4)
        {
            if let Some(detail) = diagnostic.filter(|value| !value.trim().is_empty()) {
                self.preview_message = Some(if self.source_mode == SourceMode::Window {
                    format!("Windows Graphics Capture: {detail}")
                } else {
                    format!("Windows Graphics Capture: {detail}")
                });
            } else if self.preview_message.is_none() {
                self.preview_message = Some(if self.source_mode == SourceMode::Window {
                    self.ui_text("Menunggu frame Windows Graphics Capture. Pastikan jendela target masih terbuka.").into()
                } else {
                    self.ui_text("Menunggu frame desktop dari Windows Graphics Capture. Pastikan Windows tidak terkunci.").into()
                });
            }
        }

        if self.preview_service.is_none()
            && !self.area_selecting
            && self
                .preview_retry_at
                .map(|retry_at| Instant::now() >= retry_at)
                .unwrap_or(false)
        {
            self.start_preview_service();
        }

        if self.preview_service.is_some() {
            ctx.request_repaint_after(Duration::from_millis(70));
        } else if self.preview_retry_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn start_preview_service(&mut self) {
        let window = if self.source_mode == SourceMode::Window {
            let Some(window) = self.selected_window.as_ref() else {
                self.preview_message = Some(self.ui_text("Pilih jendela target untuk memulai pratinjau.").into());
                return;
            };
            Some(window)
        } else {
            None
        };
        let capture_region = if self.source_mode == SourceMode::Region {
            self.selected_region
        } else {
            None
        };
        if self.source_mode == SourceMode::Region && capture_region.is_none() {
            self.preview_message = Some(self.ui_text("Pilih area pada desktop untuk melihat pratinjaunya.").into());
            return;
        }
        match PreviewService::start(
            self.preview_tx.clone(),
            self.screen_width,
            self.screen_height,
            self.show_cursor,
            window,
            capture_region,
        ) {
            Ok(service) => {
                self.preview_service = Some(service);
                self.preview_started_at = Instant::now();
                self.preview_message = None;
            }
            Err(error) => {
                self.preview_message = Some(error);
                self.schedule_preview_retry();
            }
        }
    }

    fn schedule_preview_retry(&mut self) {
        self.preview_retry_attempt = self.preview_retry_attempt.saturating_add(1);
        self.preview_retry_at =
            Some(Instant::now() + preview_retry_delay(self.preview_retry_attempt));
    }

    fn restart_preview(&mut self) {
        self.preview_service.take();
        while self.preview_rx.try_recv().is_ok() {}
        self.preview_texture = None;
        self.preview_has_frame = false;
        self.preview_last_frame_at = None;
        self.preview_retry_at = None;
        self.preview_retry_attempt = 0;
        self.preview_message = None;
        self.preview_started_at = Instant::now();
        self.start_preview_service();
    }

    fn begin_area_selection(&mut self) {
        if self.area_selecting || self.state != UiState::Idle {
            return;
        }
        self.error = None;
        // Stop the preview capture while the native selector is displayed so
        // its own border/instructions never appear in the Kaptur preview.
        self.preview_service.take();
        self.preview_has_frame = false;
        self.preview_last_frame_at = None;
        self.preview_retry_at = None;
        self.preview_texture = None;
        self.preview_message = Some(self.ui_text("Pemilih area desktop sedang aktif...").into());
        self.area_selecting = true;
        self.area_select_rx = Some(area_overlay::begin_selection(
            self.screen_width,
            self.screen_height,
            self.settings.language == "en",
        ));
    }

    fn poll_area_selection(&mut self) {
        let result = match self.area_select_rx.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(
                    self.ui_text("Pemilih area desktop berhenti tanpa mengirim hasil.").into(),
                )),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        let Some(result) = result else {
            return;
        };

        match result {
            Ok(Some(region)) => {
                self.selected_region = Some(region);
                self.settings.capture_region = Some(region);
                self.save();
                self.error = None;
            }
            Ok(None) => {
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error);
            }
        }
        self.area_selecting = false;
        self.area_select_rx = None;
        self.restart_preview();
    }

    fn refresh_files(&mut self) {
        let mut known_durations = self
            .files
            .iter()
            .map(|file| (file.path.clone(), file.duration.clone()))
            .collect::<HashMap<_, _>>();
        self.files.clear();
        let dir = PathBuf::from(&self.settings.output_dir);
        let _ = fs::create_dir_all(&dir);
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "mkv" | "mp4") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .map(|t| {
                    chrono::DateTime::<chrono::Local>::from(t)
                        .format("%d %b %Y, %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| "-".into());
            let duration = known_durations
                .remove(&path)
                .unwrap_or(RecordingDuration::Pending);
            self.files.push(RecordingFile {
                path,
                size: meta.len(),
                modified,
                duration,
            });
        }
        self.files.sort_by(|a, b| b.path.cmp(&a.path));
        let known: HashSet<PathBuf> = self.files.iter().map(|file| file.path.clone()).collect();
        self.thumbnail_textures
            .retain(|path, _| known.contains(path));
        self.thumbnail_attempted.retain(|path| known.contains(path));
        self.duration_attempted.retain(|path| known.contains(path));
        for file in &mut self.files {
            if matches!(file.duration, RecordingDuration::Pending)
                && self.duration_attempted.insert(file.path.clone())
            {
                if let Err(error) = self.duration_tx.send(file.path.clone()) {
                    let message = format!("Tidak dapat memproses durasi rekaman: {error}");
                    file.duration = RecordingDuration::Unavailable(message.clone());
                    self.error = Some(message);
                }
            }
        }
        // Extract thumbnails asynchronously through the Windows Shell image
        // factory. The worker caches PNG previews so later library opens are fast.
        if self.page == Page::Library {
            for file in self.files.iter().take(100) {
                if self.thumbnail_attempted.insert(file.path.clone()) {
                    let _ = self.thumbnail_tx.send(file.path.clone());
                }
            }
        }
    }

    fn poll_thumbnails(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok((path, pixels)) = self.thumbnail_rx.try_recv() {
            if !self.files.iter().any(|file| file.path == path) {
                continue;
            }
            if let Some(pixels) = pixels {
                if pixels.len() == (LIBRARY_THUMBNAIL_WIDTH * LIBRARY_THUMBNAIL_HEIGHT * 3) as usize {
                    let image = egui::ColorImage::from_rgb(
                        [LIBRARY_THUMBNAIL_WIDTH as usize, LIBRARY_THUMBNAIL_HEIGHT as usize],
                        &pixels,
                    );
                    let texture = ctx.load_texture(
                        format!(
                            "kaptur-library-thumb-{}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.thumbnail_textures.insert(path, texture);
                    changed = true;
                }
            }
        }
        if changed {
            ctx.request_repaint();
        }
    }

    fn poll_durations(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok((path, result)) = self.duration_rx.try_recv() {
            if let Some(file) = self.files.iter_mut().find(|file| file.path == path) {
                file.duration = match result {
                    Ok(duration) => RecordingDuration::Available(duration),
                    Err(error) => RecordingDuration::Unavailable(error),
                };
                changed = true;
            }
        }
        if changed {
            ctx.request_repaint();
        }
    }

    fn save(&self) {
        if let Ok(serialized) = toml::to_string_pretty(&self.settings) {
            let path = config_path();
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, serialized);
        }
    }

    fn start_recording(&mut self) {
        self.countdown.take();
        self.start_recording_inner(false);
    }

    fn start_recording_inner(&mut self, allow_missing_preview: bool) {
        self.error = None;
        if self.source_mode == SourceMode::Window && self.selected_window.is_none() {
            self.error = Some(self.ui_text("Pilih jendela target sebelum mulai merekam.").into());
            return;
        }
        if !self.preview_has_frame && !allow_missing_preview {
            self.error = Some(self.ui_text("Preview sumber belum menerima frame. Perekaman dikunci sampai sumber target terverifikasi.").into());
            return;
        }
        if let Err(message) = recorder::probe_encoder(&self.settings.encoder) {
            self.error = Some(message);
            return;
        }
        match self.source_mode {
            SourceMode::Full => {
                self.settings.capture_region = None;
                self.settings.capture_window = None;
            }
            SourceMode::Region => {
                let Some(region) = self.selected_region else {
                    self.error = Some(self.ui_text("Pilih area rekam terlebih dahulu menggunakan tombol Pilih area di desktop.").into());
                    return;
                };
                self.settings.capture_region = Some(region);
                self.settings.capture_window = None;
            }
            SourceMode::Window => {
                self.settings.capture_region = None;
                self.settings.capture_window = self.selected_window.clone();
            }
        }
        self.settings.screen_width = self.screen_width;
        self.settings.screen_height = self.screen_height;
        self.settings.draw_cursor = self.show_cursor;
        self.final_file = None;
        self.toast_on_next_stop = false;
        self.elapsed_base = Duration::ZERO;
        self.running_since = None;
        self.state = UiState::Starting;
        self.state_label = self.ui_text("Menyiapkan capture...").into();
        self.save();
        if self
            .command_tx
            .send(RecorderCommand::Start(self.settings.clone()))
            .is_err()
        {
            self.state = UiState::Idle;
            self.error = Some(self.ui_text("Worker recorder tidak berjalan.").into());
        }
    }

    fn send_command(&mut self, command: RecorderCommand, next: UiState, label: &str) {
        self.error = None;
        if matches!(&command, RecorderCommand::Stop) {
            // The timer belongs to the active session, not MP4 finalization.
            // Reset immediately for both the Stop button and global hotkey.
            self.elapsed_base = Duration::ZERO;
            self.running_since = None;
        }
        self.state = next;
        self.state_label = label.into();
        if self.command_tx.send(command).is_err() {
            self.toast_on_next_stop = false;
            self.state = UiState::Idle;
            self.running_since = None;
            self.error = Some(self.ui_text("Koneksi ke recorder terputus.").into());
        }
    }

    fn update_audio_monitoring(&mut self, ctx: &egui::Context) {
        if self.page != Page::Record || self.state != UiState::Idle {
            self.stop_audio_monitors();
            self.audio_monitor_selection = None;
            if self.state == UiState::Idle {
                self.microphone_level = 0.0;
                self.system_audio_level = 0.0;
            }
            return;
        }

        let selection = (
            self.settings.microphone_device_id.clone(),
            self.settings.system_audio_device_id.clone(),
        );
        if self.audio_monitor_selection.as_ref() != Some(&selection) {
            self.audio_monitor_error = None;
            self.stop_audio_monitors();
            self.audio_monitor_selection = Some(selection.clone());

            // Resolve localized labels before mutably borrowing the error field.
            // This keeps the field borrow disjoint from all immutable `self` access.
            let microphone_monitor_label = self.ui_text("Monitor mikrofon");
            match AudioCapture::start_monitor(AudioDevice::Microphone {
                endpoint_id: selection.0.clone(),
            }) {
                Ok(monitor) => self.microphone_monitor = Some(monitor),
                Err(error) => {
                    append_audio_monitor_error(
                        &mut self.audio_monitor_error,
                        microphone_monitor_label,
                        error,
                    );
                }
            }

            let system_audio_monitor_label = self.ui_text("Monitor suara sistem");
            match AudioCapture::start_monitor(AudioDevice::SystemLoopback {
                endpoint_id: selection.1.clone(),
            }) {
                Ok(monitor) => self.system_audio_monitor = Some(monitor),
                Err(error) => {
                    append_audio_monitor_error(
                        &mut self.audio_monitor_error,
                        system_audio_monitor_label,
                        error,
                    );
                }
            }
        }

        let microphone_label = self.ui_text("Mikrofon");
        let system_audio_label = self.ui_text("Suara sistem");
        self.microphone_level = read_monitor_level(
            &mut self.microphone_monitor,
            microphone_label,
            &mut self.audio_monitor_error,
            self.microphone_level,
        );
        self.system_audio_level = read_monitor_level(
            &mut self.system_audio_monitor,
            system_audio_label,
            &mut self.audio_monitor_error,
            self.system_audio_level,
        );
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn stop_audio_monitors(&mut self) {
        let microphone_label = self.ui_text("Mikrofon");
        let system_audio_label = self.ui_text("Suara sistem");
        if let Some(mut monitor) = self.microphone_monitor.take() {
            if let Err(error) = monitor.stop() {
                append_audio_monitor_error(&mut self.audio_monitor_error, microphone_label, error);
            }
        }
        if let Some(mut monitor) = self.system_audio_monitor.take() {
            if let Err(error) = monitor.stop() {
                append_audio_monitor_error(&mut self.audio_monitor_error, system_audio_label, error);
            }
        }
    }

    fn poll_shortcut_capture(&mut self, ctx: &egui::Context) -> bool {
        let Some(action) = self.shortcut_capture else {
            return false;
        };
        if self.page != Page::Settings {
            self.shortcut_capture = None;
            self.shortcut_capture_message = None;
            return false;
        }

        let events = ctx.input(|input| input.events.clone());
        for event in events {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            else {
                continue;
            };

            if key == egui::Key::Escape {
                self.shortcut_capture = None;
                self.shortcut_capture_message = None;
                return true;
            }

            let modifier_count =
                modifiers.ctrl as usize + modifiers.alt as usize + modifiers.shift as usize;
            if modifier_count > 2 {
                self.shortcut_capture_message = Some(
                    self.ui_text("Maksimal tiga tombol, termasuk tombol modifier.").into(),
                );
                return true;
            }

            let shortcut = ParsedShortcut {
                key,
                ctrl: modifiers.ctrl,
                alt: modifiers.alt,
                shift: modifiers.shift,
            };
            let other = match action {
                ShortcutAction::StartStop => parse_shortcut(&self.settings.pause_resume_shortcut),
                ShortcutAction::PauseResume => parse_shortcut(&self.settings.start_stop_shortcut),
            };
            if other == Some(shortcut) {
                self.shortcut_capture_message = Some(
                    self.ui_text("Kombinasi ini sudah digunakan pintasan lainnya.").into(),
                );
                return true;
            }

            let value = format_shortcut(shortcut);
            match action {
                ShortcutAction::StartStop => self.settings.start_stop_shortcut = value,
                ShortcutAction::PauseResume => self.settings.pause_resume_shortcut = value,
            }
            self.shortcut_capture = None;
            self.shortcut_capture_message = None;
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
            return true;
        }
        true
    }

    fn update_global_hotkeys(&mut self) {
        let bindings_enabled = self.shortcut_capture.is_none();
        let start_stop = if bindings_enabled {
            global_hotkey_binding(&self.settings.start_stop_shortcut)
        } else {
            Ok(None)
        };
        let pause_resume = if bindings_enabled {
            global_hotkey_binding(&self.settings.pause_resume_shortcut)
        } else {
            Ok(None)
        };
        let start_stop = match start_stop {
            Ok(binding) => binding,
            Err(error) => {
                self.error = Some(error);
                None
            }
        };
        let pause_resume = match pause_resume {
            Ok(binding) => binding,
            Err(error) => {
                self.error = Some(error);
                None
            }
        };
        if let Some(hotkeys) = self.global_hotkeys.as_mut() {
            if let Err(error) = hotkeys.set_bindings(start_stop, pause_resume) {
                self.error = Some(error);
            }
        }
    }

    fn handle_hotkeys(&mut self, capture_was_active: bool) {
        let events = {
            let Some(hotkeys) = self.global_hotkeys.as_ref() else {
                return;
            };
            let mut events = Vec::new();
            while let Ok(event) = hotkeys.try_recv() {
                events.push(event);
            }
            events
        };
        if capture_was_active || self.shortcut_capture.is_some() {
            return;
        }
        for event in events {
            match event {
                global_hotkeys::Event::Pressed(global_hotkeys::Action::StartStop) => {
                    if self.countdown.take().is_some() {
                        continue;
                    }
                    match self.state {
                        UiState::Idle => self.begin_recording_countdown(),
                        UiState::Recording | UiState::Paused => {
                            self.toast_on_next_stop = true;
                            self.send_command(
                                RecorderCommand::Stop,
                                UiState::Stopping,
                                self.ui_text("Menyelesaikan file..."),
                            );
                        },
                        _ => {}
                    }
                }
                global_hotkeys::Event::Pressed(global_hotkeys::Action::PauseResume) => {
                    match self.state {
                        UiState::Recording => {
                            self.send_command(
                                RecorderCommand::Pause,
                                UiState::Paused,
                                self.ui_text("Menjeda..."),
                            )
                        }
                        UiState::Paused => self.send_command(
                            RecorderCommand::Resume,
                            UiState::Recording,
                            self.ui_text("Melanjutkan..."),
                        ),
                        _ => {}
                    }
                }
                global_hotkeys::Event::RegistrationFailed(error) => {
                    self.error = Some(error);
                }
            }
        }
    }

    fn begin_recording_countdown(&mut self) {
        self.error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        match countdown_overlay::start(Arc::clone(&cancel)) {
            Ok(worker) => {
                self.countdown = Some(ActiveCountdown {
                    started_at: Instant::now(),
                    cancel,
                    worker: Some(worker),
                });
            }
            Err(error) => {
                self.start_recording_inner(true);
                if self.error.is_none() {
                    self.error = Some(error);
                }
            }
        }
    }

    fn poll_recording_countdown(&mut self, ctx: &egui::Context) {
        let finished = self
            .countdown
            .as_ref()
            .map(|countdown| countdown.started_at.elapsed() >= Duration::from_secs(2))
            .unwrap_or(false);
        if finished {
            self.countdown.take();
            self.start_recording_inner(true);
        } else if self.countdown.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn poll_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            match event {
                RecorderEvent::Started => {
                    self.state = UiState::Recording;
                    self.state_label = self.ui_text("Merekam").into();
                    self.running_since = Some(Instant::now());
                }
                RecorderEvent::Paused => {
                    if let Some(start) = self.running_since.take() {
                        self.elapsed_base += start.elapsed();
                    }
                    self.state = UiState::Paused;
                    self.state_label = self.ui_text("Dijeda").into();
                }
                RecorderEvent::Resumed => {
                    self.state = UiState::Recording;
                    self.state_label = self.ui_text("Merekam").into();
                    self.running_since = Some(Instant::now());
                }
                RecorderEvent::Stopped(path) => {
                    self.running_since = None;
                    self.elapsed_base = Duration::ZERO;
                    self.state = UiState::Idle;
                    self.state_label = self.ui_text("Rekaman selesai").into();
                    if self.toast_on_next_stop {
                        saved_overlay::show_saved_toast(&path, self.settings.language == "en");
                    }
                    self.toast_on_next_stop = false;
                    self.final_file = Some(path);
                    self.microphone_level = 0.0;
                    self.system_audio_level = 0.0;
                    if self.page == Page::Library {
                        self.refresh_files();
                    }
                }
                RecorderEvent::Failed(message) => {
                    self.toast_on_next_stop = false;
                    self.state = UiState::Idle;
                    self.running_since = None;
                    self.elapsed_base = Duration::ZERO;
                    self.state_label = self.ui_text("Recorder berhenti karena error").into();
                    self.error = Some(message);
                    self.microphone_level = 0.0;
                    self.system_audio_level = 0.0;
                    if self.page == Page::Library {
                        self.refresh_files();
                    }
                }
                RecorderEvent::AudioLevels { microphone, system } => {
                    self.microphone_level = microphone;
                    self.system_audio_level = system;
                }
            }
        }
    }

    fn elapsed(&self) -> Duration {
        self.elapsed_base + self.running_since.map(|s| s.elapsed()).unwrap_or_default()
    }

    fn ui_text(&self, value: &'static str) -> &'static str {
        localization::text(&self.settings.language, value)
    }

    fn set_page(&mut self, page: Page) {
        self.page = page;
        if page == Page::Library {
            self.refresh_files();
        }
    }

    fn draw_titlebar(&mut self, ui: &mut egui::Ui, rect: Rect, _compact: bool) {
        ui.set_clip_rect(rect);
        ui.spacing_mut().item_spacing.x = 0.0;

        // Brand area doubles as a reliable drag handle.
        ui.add_space(14.0);
        let (brand_rect, brand_response) =
            ui.allocate_exact_size(Vec2::new(74.0, 44.0), Sense::drag());
        let logo = Rect::from_center_size(
            Pos2::new(brand_rect.left() + 11.0, brand_rect.center().y),
            Vec2::splat(22.0),
        );
        ui.painter().image(
            self.logo_texture.id(),
            logo,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().text(
            Pos2::new(brand_rect.left() + 29.0, brand_rect.center().y),
            Align2::LEFT_CENTER,
            "Kaptur",
            semibold_font(14.0),
            TEXT,
        );
        if brand_response.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        ui.add_space(24.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        let record_label = self.ui_text("Rekam");
        let library_label = self.ui_text("Rekaman");
        let settings_label = self.ui_text("Pengaturan");
        self.draw_tab(ui, Page::Record, record_label, 68.0);
        self.draw_tab(ui, Page::Library, library_label, 84.0);
        self.draw_tab(ui, Page::Settings, settings_label, 104.0);
        ui.spacing_mut().item_spacing.x = 0.0;

        // The flexible titlebar area is also draggable. Keeping it separate
        // from tabs and window buttons avoids swallowing their click events.
        const CONTROL_W: f32 = 46.0;
        let drag_width = (ui.available_width() - CONTROL_W * 3.0).max(0.0);
        if drag_width > 1.0 {
            let (drag_rect, drag_response) =
                ui.allocate_exact_size(Vec2::new(drag_width, 44.0), Sense::drag());
            if drag_response.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            // Keep the unused titlebar area visually quiet while exposing a
            // predictable drag surface across most of the top edge.
            let _ = drag_rect;
        }

        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));

        // Minimize
        let (min_rect, min_response) =
            ui.allocate_exact_size(Vec2::new(CONTROL_W, 44.0), Sense::click());
        if min_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(min_rect, egui::CornerRadius::same(0), SURFACE2);
        }
        ui.painter().line_segment(
            [
                Pos2::new(min_rect.center().x - 6.0, min_rect.center().y + 4.0),
                Pos2::new(min_rect.center().x + 6.0, min_rect.center().y + 4.0),
            ],
            Stroke::new(1.4_f32, if min_response.hovered() { TEXT } else { MUTED }),
        );
        if min_response.clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        // Maximize / restore
        let (max_rect, max_response) =
            ui.allocate_exact_size(Vec2::new(CONTROL_W, 44.0), Sense::click());
        if max_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(max_rect, egui::CornerRadius::same(0), SURFACE2);
        }
        let box_rect = Rect::from_center_size(max_rect.center(), Vec2::splat(12.0));
        if maximized {
            let back = box_rect.translate(Vec2::new(-2.0, 2.0));
            ui.painter().rect_stroke(
                back,
                egui::CornerRadius::same(1),
                Stroke::new(1.2_f32, MUTED),
                StrokeKind::Inside,
            );
        }
        ui.painter().rect_stroke(
            box_rect,
            egui::CornerRadius::same(1),
            Stroke::new(1.3_f32, if max_response.hovered() { TEXT } else { MUTED }),
            StrokeKind::Inside,
        );
        if max_response.clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }

        // Keep the glyph compact while preserving a full-size click target.
        let (close_rect, close_response) =
            ui.allocate_exact_size(Vec2::new(CONTROL_W, 44.0), Sense::click());
        if close_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(close_rect, egui::CornerRadius::same(0), REC);
        }
        let half = 6.0;
        let cross_color = if close_response.hovered() {
            Color32::WHITE
        } else {
            MUTED
        };
        ui.painter().line_segment(
            [
                Pos2::new(close_rect.center().x - half, close_rect.center().y - half),
                Pos2::new(close_rect.center().x + half, close_rect.center().y + half),
            ],
            Stroke::new(1.4_f32, cross_color),
        );
        ui.painter().line_segment(
            [
                Pos2::new(close_rect.center().x + half, close_rect.center().y - half),
                Pos2::new(close_rect.center().x - half, close_rect.center().y + half),
            ],
            Stroke::new(1.4_f32, cross_color),
        );
        if close_response.clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn draw_tab(&mut self, ui: &mut egui::Ui, page: Page, label: &str, width: f32) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let active = self.page == page;
        let color = if active {
            TEXT
        } else if response.hovered() {
            TEXT
        } else {
            MUTED
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
        if active {
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left(), rect.bottom() - 1.0),
                    Pos2::new(rect.right(), rect.bottom() - 1.0),
                ],
                Stroke::new(2.0_f32, ACCENT),
            );
        }
        if response.clicked() {
            self.set_page(page);
        }
    }

    fn draw_source_column(&mut self, ui: &mut egui::Ui) {
        let enabled = self.state == UiState::Idle;
        ui.add_enabled_ui(enabled, |ui| {
            heading(ui, self.ui_text("Sumber"));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if mode_button(ui, SourceMode::Full, self.source_mode, self.ui_text("Layar penuh"), self.ui_text("Monitor utama")) {
                    self.set_source_mode(SourceMode::Full);
                }
                if mode_button(
                    ui,
                    SourceMode::Window,
                    self.source_mode,
                    self.ui_text("Jendela"),
                    self.ui_text("Pilih jendela target"),
                ) {
                    self.set_source_mode(SourceMode::Window);
                }
                if mode_button(ui, SourceMode::Region, self.source_mode, self.ui_text("Area"), self.ui_text("Pilih di layar asli")) {
                    self.set_source_mode(SourceMode::Region);
                }
            });

            ui.add_space(16.0);
            match self.source_mode {
                SourceMode::Full => {
                    ui.label(RichText::new(self.ui_text("Monitor yang direkam")).size(13.0).color(MUTED));
                    ui.add_space(5.0);
                    field_value(
                        ui,
                        &format!("{} · {} × {}", self.ui_text("Layar utama"), self.screen_width, self.screen_height),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(self.ui_text("Seluruh area monitor utama akan direkam.")).size(12.0).color(MUTED));
                }
                SourceMode::Region => {
                    ui.label(RichText::new(self.ui_text("Area yang direkam")).size(13.0).color(MUTED));
                    ui.add_space(5.0);
                    if let Some(region) = self.selected_region {
                        field_value(ui, &format!("{} × {} px", region.width, region.height));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{}: X {}, Y {}", self.ui_text("Posisi desktop"), region.x, region.y))
                                .size(11.5)
                                .color(MUTED),
                        );
                    } else {
                        field_value(ui, self.ui_text("Belum ada area dipilih"));
                    }
                    ui.add_space(8.0);
                    let select_label = if self.area_selecting {
                        self.ui_text("Menunggu pilihan desktop...")
                    } else if self.selected_region.is_some() {
                        self.ui_text("Pilih ulang area di desktop")
                    } else {
                        self.ui_text("Pilih area di desktop")
                    };
                    let selection_button = small_button(ui, select_label, true);
                    if selection_button.clicked() && !self.area_selecting {
                        self.begin_area_selection();
                    }
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new(self.ui_text("Kaptur disembunyikan sementara. Tarik kotak langsung di layar Windows, lalu lepaskan mouse untuk mengonfirmasi. Tekan Esc untuk batal."))
                            .size(11.5)
                            .color(MUTED),
                    );
                    if self.area_selecting {
                        ui.add_space(5.0);
                        notice(ui, self.ui_text("Pemilih area sedang aktif di desktop asli."), ACCENT);
                    }
                    if self.selected_region.is_some() {
                        ui.add_space(6.0);
                        if small_button(ui, self.ui_text("Hapus pilihan area"), false).clicked() {
                            self.selected_region = None;
                            self.settings.capture_region = None;
                            self.save();
                            self.restart_preview();
                        }
                    }
                }
                SourceMode::Window => {
                    ui.label(RichText::new(self.ui_text("Jendela target")).size(13.0).color(MUTED));
                    ui.add_space(5.0);

                    let windows = self.available_windows.clone();
                    let selected_hwnd = self
                        .selected_window
                        .as_ref()
                        .map(|window| window.hwnd);
                    let selected_name = self
                        .selected_window
                        .as_ref()
                        .map(WindowTarget::display_name);
                    let selected_name_compact = selected_name
                        .as_deref()
                        .map(|name| compact_window_label(name, 25));
                    let mut selected_window = None;
                    let mut refresh = false;
                    let picker_width = ui.available_width();
                    let picker_response = egui::ComboBox::from_id_salt("capture-target-window")
                        .selected_text(
                            selected_name_compact
                                .as_deref()
                                 .unwrap_or(self.ui_text("Pilih jendela target")),
                        )
                        .width(picker_width)
                        .show_ui(ui, |ui| {
                            ui.set_min_width(picker_width);
                            for window in &windows {
                                let label = format!(
                                    "{} · {} × {}",
                                    window.display_name(),
                                    window.width,
                                    window.height
                                );
                                let option_response = ui.selectable_label(
                                    selected_hwnd == Some(window.hwnd),
                                    compact_window_label(&label, 42),
                                );
                                option_response.clone().on_hover_text(&label);
                                if option_response.clicked() {
                                    selected_window = Some(window.clone());
                                }
                            }
                        });
                    if let Some(full_name) = selected_name.as_deref() {
                        picker_response.response.clone().on_hover_text(full_name);
                    }
                    if picker_response.response.clicked() {
                        self.refresh_window_targets(true);
                    }
                    if full_width_small_button(ui, self.ui_text("Muat ulang daftar jendela")).clicked() {
                        refresh = true;
                    }
                    if let Some(window) = selected_window {
                        self.selected_window = Some(window);
                        self.error = None;
                        self.restart_preview();
                    }
                    if refresh {
                        self.refresh_window_targets(true);
                    }
                    if let Some(window) = self.selected_window.as_ref() {
                        field_value(
                            ui,
                            &format!(
                                "{} · {} × {}",
                                window.display_name(),
                                window.width,
                                window.height
                            ),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                self.ui_text("Pratinjau dan rekaman hanya menangkap jendela target ini."),
                            )
                            .size(12.0)
                            .color(MUTED),
                        );
                    } else {
                        field_value(ui, self.ui_text("Belum ada jendela target dipilih"));
                        ui.add_space(8.0);
                        let message = self
                            .window_list_error
                            .as_deref()
                            .map(|value| localization::message(&self.settings.language, value))
                            .unwrap_or_else(|| self.ui_text("Pilih jendela yang terlihat dan tidak diminimalkan.").to_owned());
                        ui.label(RichText::new(message).size(12.0).color(MUTED));
                    }
                }
            }
            ui.add_space(16.0);
            let cursor_label = self.ui_text("Tampilkan kursor");
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 20.0;
                let cursor_response = ui.checkbox(&mut self.show_cursor, cursor_label);
                if cursor_response.changed() {
                    self.settings.draw_cursor = self.show_cursor;
                    self.save();
                    self.restart_preview();
                }
            });
        });
    }

    fn set_source_mode(&mut self, mode: SourceMode) {
        if self.source_mode == mode {
            return;
        }
        self.source_mode = mode;
        if mode == SourceMode::Region {
            self.selected_region = self.settings.capture_region;
        }
        if mode == SourceMode::Window {
            self.refresh_window_targets(false);
        }
        self.restart_preview();
    }

    fn refresh_window_targets(&mut self, restart_preview: bool) {
        let previous_selection = self.selected_window.clone();
        match window_capture::enumerate_windows() {
            Ok(windows) => {
                if let Some(selected_hwnd) = self.selected_window.as_ref().map(|window| window.hwnd)
                {
                    self.selected_window = windows
                        .iter()
                        .find(|window| window.hwnd == selected_hwnd)
                        .cloned();
                }
                self.available_windows = windows;
                self.window_list_error = None;
            }
            Err(error) => {
                self.available_windows.clear();
                self.selected_window = None;
                self.window_list_error = Some(error);
            }
        }
        if restart_preview
            && self.source_mode == SourceMode::Window
            && self.selected_window != previous_selection
        {
            self.restart_preview();
        }
    }

    fn draw_record_center(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let title = if self.source_mode == SourceMode::Window {
                self.ui_text("Pratinjau jendela")
            } else {
                self.ui_text("Pratinjau desktop")
            };
            ui.label(RichText::new(title).size(13.0).strong().color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let status = if self.preview_has_frame {
                    if self.settings.language == "en" {
                        format!(
                            "LIVE · preview {} FPS · record {} FPS",
                            preview::PREVIEW_FPS,
                            self.settings.fps
                        )
                    } else {
                        format!(
                            "LIVE · preview {} FPS · rekam {} FPS",
                            preview::PREVIEW_FPS,
                            self.settings.fps
                        )
                    }
                } else {
                    self.ui_text("PREVIEW TIDAK AKTIF").to_owned()
                };
                let color = if self.preview_has_frame { OK } else { WARN };
                ui.label(RichText::new(status).size(11.5).strong().color(color));
            });
        });
        ui.add_space(10.0);
        self.draw_live_preview(ui);
        ui.add_space(14.0);
        self.draw_transport(ui);
        if let Some(error) = self.error.as_deref() {
            ui.add_space(10.0);
            let display_error = localization::message(&self.settings.language, error);
            notice(ui, &display_error, REC_DOT);
        }
        if let Some(path) = self.final_file.clone() {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        self.ui_text("Tersimpan"),
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                if small_button(ui, self.ui_text("Tampilkan di folder"), false).clicked() {
                    if let Err(error) = open_in_explorer(&path) {
                        self.error = Some(error);
                    }
                }
            });
        }
    }

    fn draw_live_preview(&mut self, ui: &mut egui::Ui) {
        // View-only preview. Area selection is performed on the real Windows
        // desktop by area_overlay.rs, never by dragging over this scaled image.
        let available_width = ui.available_width().max(180.0);
        let wide_layout = ui.ctx().screen_rect().width() > 980.0;
        let max_height = (ui.available_height() - 188.0).max(96.0);
        let aspect_ratio = self
            .preview_texture
            .as_ref()
            .map(|texture| {
                let [width, height] = texture.size();
                width as f32 / height.max(1) as f32
            })
            .unwrap_or_else(|| {
                self.selected_window
                    .as_ref()
                    .filter(|_| self.source_mode == SourceMode::Window)
                    .map(|window| window.width as f32 / window.height.max(1) as f32)
                    .or_else(|| {
                        self.selected_region
                            .filter(|_| self.source_mode == SourceMode::Region)
                            .map(|region| region.width as f32 / region.height.max(1) as f32)
                    })
                    .unwrap_or_else(|| self.screen_width as f32 / self.screen_height.max(1) as f32)
            });
        let size = preview_display_size(available_width, max_height, aspect_ratio, wide_layout);
        let (layout_rect, _) =
            ui.allocate_exact_size(Vec2::new(available_width, size.y), Sense::hover());
        let rect = Rect::from_center_size(layout_rect.center(), size);
        let painter = ui
            .painter()
            .with_clip_rect(layout_rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, egui::CornerRadius::same(6), Color32::BLACK);

        if let Some(texture) = self.preview_texture.as_ref() {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let message = self.preview_message.as_deref().unwrap_or(
                if self.source_mode == SourceMode::Window {
                    self.ui_text("Membuka Windows Graphics Capture...")
                } else {
                    self.ui_text("Membuka capture desktop...")
                },
            );
            let display_message = localization::message(&self.settings.language, message);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                &display_message,
                FontId::proportional(13.0),
                MUTED,
            );
        }

        let source_label = match self.source_mode {
            SourceMode::Window => self
                .selected_window
                .as_ref()
                .map(|window| format!("WINDOW LIVE  ·  {} × {}", window.width, window.height))
                .unwrap_or_else(|| self.ui_text("PILIH JENDELA TARGET").to_owned()),
            SourceMode::Region => self
                .selected_region
                .map(|region| {
                    format!(
                        "AREA LIVE  ·  {} × {}  ·  X {}, Y {}",
                        region.width, region.height, region.x, region.y
                    )
                })
                .unwrap_or_else(|| self.ui_text("PILIH AREA REKAMAN").to_owned()),
            SourceMode::Full => format!(
                "DESKTOP LIVE  ·  {} × {}",
                self.screen_width, self.screen_height
            ),
        };
        let label_width =
            (source_label.len() as f32 * 6.4 + 18.0).min((rect.width() - 16.0).max(120.0));
        let label_rect = Rect::from_min_size(
            rect.left_bottom() + Vec2::new(8.0, -29.0),
            Vec2::new(label_width, 21.0),
        );
        painter.rect_filled(
            label_rect,
            egui::CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(10, 15, 22, 220),
        );
        painter.text(
            label_rect.left_center() + Vec2::new(8.0, 0.0),
            Align2::LEFT_CENTER,
            source_label,
            FontId::proportional(10.5),
            TEXT,
        );

        if matches!(self.state, UiState::Recording | UiState::Paused) {
            let (label, color) = if self.state == UiState::Paused {
                (self.ui_text("DIJEDA"), WARN)
            } else {
                ("LIVE REC", REC_DOT)
            };
            let badge = Rect::from_min_size(
                rect.right_top() + Vec2::new(-92.0, 9.0),
                Vec2::new(82.0, 25.0),
            );
            painter.rect_filled(
                badge,
                egui::CornerRadius::same(13),
                Color32::from_rgba_unmultiplied(10, 15, 22, 220),
            );
            painter.circle_filled(Pos2::new(badge.left() + 12.0, badge.center().y), 4.0, color);
            painter.text(
                Pos2::new(badge.left() + 23.0, badge.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(10.0),
                TEXT,
            );
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                Stroke::new(2.5_f32, color),
                StrokeKind::Inside,
            );
        } else {
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                Stroke::new(1.0_f32, LINE),
                StrokeKind::Inside,
            );
        }

        ui.add_space(7.0);
        let helper = match self.source_mode {
            SourceMode::Window => self.ui_text("Preview dan rekaman hanya menangkap jendela target yang dipilih.").to_owned(),
            SourceMode::Region => match self.selected_region {
                Some(region) if self.settings.language == "en" => format!("Preview shows the captured region: {} × {} px at X {}, Y {}. Adjust it with Select region on desktop.", region.width, region.height, region.x, region.y),
                Some(region) => format!("Preview menampilkan area yang akan direkam: {} × {} px pada X {}, Y {}. Ubah batasnya melalui tombol Pilih area di desktop.", region.width, region.height, region.x, region.y),
                None if self.settings.language == "en" => "Select a region on the Windows desktop; preview will show the same crop as the recording.".to_owned(),
                None => "Pilih area pada desktop Windows; preview akan menampilkan crop yang sama dengan hasil rekaman.".to_owned(),
            },
            SourceMode::Full if self.settings.language == "en" => "Live desktop preview. Region selection is performed directly on the Windows desktop.".to_owned(),
            SourceMode::Full => "Preview live desktop. Pemilihan area selalu dilakukan langsung pada desktop Windows.".to_owned(),
        };
        ui.label(RichText::new(helper).size(11.5).color(MUTED));
        if !self.preview_has_frame
            && !(self.source_mode == SourceMode::Region && self.selected_region.is_none())
        {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.ui_text("Pratinjau belum aktif"))
                        .size(11.5)
                        .color(WARN),
                );
                if small_button(ui, self.ui_text("Coba ulang pratinjau"), false).clicked() {
                    self.restart_preview();
                }
            });
        }
    }

    fn draw_transport(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (main_text, state_tag) = match self.state {
                        UiState::Idle => (self.ui_text("Mulai rekam"), "idle"),
                        UiState::Starting => (self.ui_text("Menyiapkan..."), "busy"),
                        UiState::Recording | UiState::Paused | UiState::Stopping => {
                            (self.ui_text("Berhenti"), "rec")
                        }
                    };
                    let source_ready = match self.source_mode {
                        SourceMode::Full => self.preview_has_frame,
                        SourceMode::Region => {
                            self.preview_has_frame && self.selected_region.is_some()
                        }
                        SourceMode::Window => {
                            self.preview_has_frame && self.selected_window.is_some()
                        }
                    };
                    let main_enabled =
                        (self.state == UiState::Idle && source_ready)
                            || matches!(self.state, UiState::Recording | UiState::Paused);
                    let rec_response = record_button(ui, main_text, state_tag, main_enabled);
                    if rec_response.clicked() && main_enabled {
                        match self.state {
                            UiState::Idle => self.start_recording(),
                            UiState::Recording | UiState::Paused => self.send_command(
                                RecorderCommand::Stop,
                                UiState::Stopping,
                                self.ui_text("Menyelesaikan file..."),
                            ),
                            _ => {}
                        }
                    }
                    if matches!(self.state, UiState::Recording | UiState::Paused) {
                        ui.add_space(2.0);
                        let pause_text = if self.state == UiState::Paused {
                            self.ui_text("Lanjutkan")
                        } else {
                            self.ui_text("Jeda")
                        };
                        let pause_width = if self.state == UiState::Paused {
                            112.0
                        } else {
                            82.0
                        };
                        let pause = secondary_button(ui, pause_text, pause_width, 40.0);
                        if pause.clicked() {
                            if self.state == UiState::Recording {
                                self.send_command(
                                    RecorderCommand::Pause,
                                    UiState::Paused,
                                    self.ui_text("Menjeda..."),
                                );
                            } else if self.state == UiState::Paused {
                                self.send_command(
                                    RecorderCommand::Resume,
                                    UiState::Recording,
                                    self.ui_text("Melanjutkan..."),
                                );
                            }
                        }
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let timer_color = match self.state {
                            UiState::Recording => TEXT,
                            UiState::Paused => WARN,
                            _ => MUTED,
                        };
                        ui.label(
                            RichText::new(format_duration(self.elapsed()))
                                .font(FontId::proportional(34.0))
                                .strong()
                                .color(timer_color),
                        );
                        let hint = match self.state {
                            UiState::Idle => self.ui_text("Tekan F9 untuk mulai"),
                            UiState::Recording => self.ui_text("F9 berhenti, F10 jeda"),
                            UiState::Paused => self.ui_text("F10 untuk melanjutkan"),
                            UiState::Starting => self.ui_text("Menyiapkan sumber capture"),
                            UiState::Stopping => self.ui_text("Menyimpan rekaman"),
                        };
                        ui.label(RichText::new(hint).size(12.0).color(MUTED));
                    });
                    ui.add_space(14.0);
                    ui.columns(4, |columns| {
                        for column in columns.iter_mut() {
                            column.spacing_mut().item_spacing.x = 12.0;
                            column.spacing_mut().item_spacing.y = 0.0;
                        }
                        for (i, label) in [self.ui_text("Ukuran berkas"), self.ui_text("Bitrate"), self.ui_text("Frame terlewat"), "FPS"]
                            .iter()
                            .enumerate()
                        {
                            columns[i].vertical(|ui| {
                                ui.label(RichText::new(*label).size(12.0).color(MUTED));
                                let val = if self.state == UiState::Recording {
                                    match i {
                                        0 => self.ui_text("Sedang ditulis").into(),
                                        1 => format!("{} Mbps", self.settings.bitrate_mbps),
                                        2 => "—".into(),
                                        _ => format!("{}", self.settings.fps),
                                    }
                                } else {
                                    "-".into()
                                };
                                ui.label(RichText::new(val).size(14.0).strong().color(TEXT));
                            });
                        }
                    });
                });
            });
    }

    fn draw_audio_column(&mut self, ui: &mut egui::Ui) {
        heading(ui, self.ui_text("Audio"));
        let configurable = self.state == UiState::Idle;
        let microphone_label = self.ui_text("Mikrofon");
        let system_audio_label = self.ui_text("Suara sistem");
        let microphone_changed = draw_audio_channel(
            ui,
            microphone_label,
            AudioChannelIcon::Microphone,
            "microphone-device",
            "Default Windows (input)",
            self.ui_text("Perangkat tidak tersedia"),
            &mut self.settings.microphone_device_id,
            &self.microphone_devices,
            &mut self.settings.microphone_gain_db,
            &mut self.settings.microphone_muted,
            self.microphone_level,
            configurable,
        );
        let system_changed = draw_audio_channel(
            ui,
            system_audio_label,
            AudioChannelIcon::Speaker,
            "system-audio-device",
            "Default Windows (loopback)",
            self.ui_text("Perangkat tidak tersedia"),
            &mut self.settings.system_audio_device_id,
            &self.system_audio_devices,
            &mut self.settings.system_audio_gain_db,
            &mut self.settings.system_audio_muted,
            self.system_audio_level,
            configurable,
        );
        if microphone_changed || system_changed {
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
        }
        if let Some(error) = self.audio_device_error.as_deref() {
            ui.add_space(-2.0);
            let display_error = localization::message(&self.settings.language, error);
            ui.label(
                RichText::new(format!("{}: {display_error}", self.ui_text("Daftar perangkat audio gagal dimuat")))
                    .size(11.0)
                    .color(WARN),
            );
        }
        if let Some(error) = self.audio_monitor_error.as_deref() {
            ui.add_space(-2.0);
            let display_error = localization::message(&self.settings.language, error);
            ui.label(RichText::new(display_error).size(11.0).color(WARN));
        }

        heading(ui, self.ui_text("Hasil rekaman"));
        summary_row(
            ui,
            self.ui_text("Format"),
            "MP4",
        );
        let video = format!(
            "{} · {} FPS · {} Mbps",
            self.settings.codec_label(),
            self.settings.fps,
            self.settings.bitrate_mbps
        );
        summary_row(ui, self.ui_text("Video"), &video);
        let audio_summary = match (
            self.settings.microphone_muted,
            self.settings.system_audio_muted,
        ) {
            (false, false) => self.ui_text("Mikrofon + suara sistem (AAC, campuran)").to_owned(),
            (false, true) => self.ui_text("Mikrofon (AAC)").to_owned(),
            (true, false) => self.ui_text("Suara sistem (AAC)").to_owned(),
            (true, true) => self.ui_text("Nonaktif").to_owned(),
        };
        summary_row(ui, self.ui_text("Audio"), &audio_summary);
        let output_dir = PathBuf::from(&self.settings.output_dir);
        let folder_name = output_dir
            .file_name()
            .unwrap_or(output_dir.as_os_str())
            .to_string_lossy();
        summary_path_row(ui, self.ui_text("Disimpan di"), &folder_name, &self.settings.output_dir);
        ui.horizontal(|ui| {
            let link = ui.add(
                egui::Label::new(RichText::new(self.ui_text("Ubah di pengaturan")).size(12.5).color(ACCENT))
                    .sense(Sense::click()),
            );
            if link.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if link.clicked() {
                self.page = Page::Settings;
            }
        });
    }

    fn draw_library_page(&mut self, ui: &mut egui::Ui) {
        // Build the library from explicitly bounded rows. The previous nested
        // horizontal layouts measured the action buttons using intrinsic text
        // widths and could push the final button beyond the native viewport.
        let page_width = ui.available_width().max(260.0);
        ui.add_space(20.0);

        // Header: fixed full-width row, with the folder action anchored to the
        // right edge rather than relying on a right-to-left nested layout.
        let (header_rect, _) = ui.allocate_exact_size(Vec2::new(page_width, 40.0), Sense::hover());
        let header_painter = ui
            .painter()
            .with_clip_rect(header_rect.intersect(ui.clip_rect()));
        header_painter.text(
            Pos2::new(header_rect.left(), header_rect.center().y),
            Align2::LEFT_CENTER,
            if self.settings.language == "en" {
                format!("{} recordings", self.files.len())
            } else {
                format!("{} rekaman", self.files.len())
            },
            semibold_font(15.0),
            TEXT,
        );

        let folder_rect = Rect::from_min_size(
            Pos2::new(header_rect.right() - 128.0, header_rect.top()),
            Vec2::new(128.0, 40.0),
        );
        let mut folder_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("kaptur-library-open-folder")
                .max_rect(folder_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        folder_ui.set_clip_rect(folder_rect.intersect(ui.clip_rect()));
        if folder_button(&mut folder_ui, 128.0, 40.0, self.ui_text("Buka folder")).clicked() {
            if let Err(error) = open_in_explorer(Path::new(&self.settings.output_dir)) {
                self.error = Some(error);
            }
        }

        ui.add_space(12.0);
        let compact = page_width <= 980.0;
        let row_height = if compact { 148.0 } else { 74.0 };
        let empty_height = 104.0;

        egui::Frame::new()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::same(0))
            .show(ui, |list_ui| {
                let list_width = list_ui.available_width().min(page_width).max(240.0);
                list_ui.set_min_width(list_width);
                if self.files.is_empty() {
                    let (empty_rect, _) = list_ui
                        .allocate_exact_size(Vec2::new(list_width, empty_height), Sense::hover());
                    let painter = list_ui
                        .painter()
                        .with_clip_rect(empty_rect.intersect(list_ui.clip_rect()));
                    painter.text(
                        Pos2::new(empty_rect.center().x, empty_rect.center().y - 9.0),
                        Align2::CENTER_CENTER,
                        self.ui_text("Belum ada rekaman"),
                        semibold_font(15.0),
                        TEXT,
                    );
                    painter.text(
                        Pos2::new(empty_rect.center().x, empty_rect.center().y + 14.0),
                        Align2::CENTER_CENTER,
                        self.ui_text("Video yang selesai direkam akan muncul di sini."),
                        FontId::proportional(12.0),
                        MUTED,
                    );
                } else {
                    let files = self.files.clone();
                    for (index, file) in files.iter().enumerate() {
                        let (row_rect, row_response) = list_ui
                            .allocate_exact_size(Vec2::new(list_width, row_height), Sense::hover());
                        let row_fill = if row_response.hovered() {
                            SURFACE2
                        } else {
                            SURFACE
                        };
                        let row_painter = list_ui
                            .painter()
                            .with_clip_rect(row_rect.intersect(list_ui.clip_rect()));
                        row_painter.rect_filled(row_rect, egui::CornerRadius::same(0), row_fill);
                        if index > 0 {
                            row_painter.line_segment(
                                [row_rect.left_top(), row_rect.right_top()],
                                Stroke::new(1.0_f32, LINE),
                            );
                        }

                        let (thumb_rect, metadata_rect, actions_rect) = if compact {
                            let thumb = Rect::from_min_size(
                                row_rect.left_top() + Vec2::new(14.0, 12.0),
                                Vec2::new(72.0, 40.5),
                            );
                            let actions = Rect::from_min_size(
                                Pos2::new(row_rect.left() + 14.0, row_rect.top() + 68.0),
                                Vec2::new((list_width - 28.0).max(1.0), 32.0),
                            );
                            let metadata = Rect::from_min_max(
                                Pos2::new(thumb.right() + 14.0, row_rect.top() + 12.0),
                                Pos2::new(row_rect.right() - 14.0, row_rect.top() + 63.0),
                            );
                            (thumb, metadata, actions)
                        } else {
                            let thumb = Rect::from_min_size(
                                row_rect.left_top() + Vec2::new(14.0, 10.0),
                                Vec2::new(96.0, 54.0),
                            );
                            let action_width = 340.0;
                            let actions = Rect::from_min_size(
                                Pos2::new(row_rect.right() - 14.0 - action_width, row_rect.top()),
                                Vec2::new(action_width, row_height),
                            );
                            let metadata = Rect::from_min_max(
                                Pos2::new(thumb.right() + 14.0, row_rect.top()),
                                Pos2::new(
                                    (actions.left() - 14.0).max(thumb.right() + 24.0),
                                    row_rect.bottom(),
                                ),
                            );
                            (thumb, metadata, actions)
                        };

                        let thumbnail = self.thumbnail_textures.get(&file.path);
                        paint_library_thumbnail(&row_painter, thumb_rect, thumbnail);

                        let name = file
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| self.ui_text("Rekaman").into());
                        let meta = format!("{}, {}", human_size(file.size), file.modified);
                        let (duration_label, duration_error) = match &file.duration {
                            RecordingDuration::Pending => (self.ui_text("Durasi: membaca...").to_owned(), None),
                            RecordingDuration::Available(duration) => {
                                let prefix = if self.settings.language == "en" { "Duration" } else { "Durasi" };
                                (format!("{prefix}: {}", format_duration(*duration)), None)
                            }
                            RecordingDuration::Unavailable(error) => {
                                (self.ui_text("Durasi: tidak tersedia").to_owned(), Some(error.as_str()))
                            }
                        };
                        if let Some(error) = duration_error {
                            let display_error = localization::message(&self.settings.language, error);
                            row_response.on_hover_text(display_error);
                        }
                        let metadata_painter = row_painter
                            .with_clip_rect(metadata_rect.intersect(row_painter.clip_rect()));
                        if compact {
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), metadata_rect.top() + 10.0),
                                Align2::LEFT_CENTER,
                                name,
                                semibold_font(14.0),
                                TEXT,
                            );
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), metadata_rect.top() + 31.0),
                                Align2::LEFT_CENTER,
                                duration_label,
                                FontId::proportional(12.0),
                                MUTED,
                            );
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), metadata_rect.top() + 52.0),
                                Align2::LEFT_CENTER,
                                meta,
                                FontId::proportional(12.0),
                                MUTED,
                            );
                        } else {
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), row_rect.center().y - 17.0),
                                Align2::LEFT_CENTER,
                                name,
                                semibold_font(14.0),
                                TEXT,
                            );
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), row_rect.center().y),
                                Align2::LEFT_CENTER,
                                duration_label,
                                FontId::proportional(12.0),
                                MUTED,
                            );
                            metadata_painter.text(
                                Pos2::new(metadata_rect.left(), row_rect.center().y + 17.0),
                                Align2::LEFT_CENTER,
                                meta,
                                FontId::proportional(11.5),
                                MUTED,
                            );
                        }

                        // Buttons live in their own fixed-width area, so neither
                        // label length nor metadata can shift them past the edge.
                        let mut actions_ui = list_ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("kaptur-library-row-actions", index))
                                .max_rect(actions_rect)
                                .layout(Layout::right_to_left(Align::Center)),
                        );
                        actions_ui.set_clip_rect(actions_rect.intersect(list_ui.clip_rect()));
                        actions_ui.spacing_mut().item_spacing.x = 8.0;
                        if compact {
                            actions_ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                if small_button(ui, self.ui_text("Putar"), false).clicked() {
                                    open_file(&file.path);
                                }
                                if small_button(ui, self.ui_text("Tampilkan di folder"), false).clicked() {
                                    if let Err(error) = open_in_explorer(&file.path) {
                                        self.error = Some(error);
                                    }
                                }
                                if danger_small_button(ui, self.ui_text("Hapus")).clicked() {
                                    match fs::remove_file(&file.path) {
                                        Ok(()) => {
                                            self.thumbnail_textures.remove(&file.path);
                                            self.thumbnail_attempted.remove(&file.path);
                                            self.refresh_files();
                                        }
                                        Err(error) => {
                                            self.error =
                                                Some(format!("{}: {error}", self.ui_text("Gagal menghapus rekaman")))
                                        }
                                    }
                                }
                            });
                        } else {
                            if danger_small_button(&mut actions_ui, self.ui_text("Hapus")).clicked() {
                                match fs::remove_file(&file.path) {
                                    Ok(()) => {
                                        self.thumbnail_textures.remove(&file.path);
                                        self.thumbnail_attempted.remove(&file.path);
                                        self.refresh_files();
                                    }
                                    Err(error) => {
                                        self.error =
                                            Some(format!("{}: {error}", self.ui_text("Gagal menghapus rekaman")))
                                    }
                                }
                            }
                            if small_button(&mut actions_ui, self.ui_text("Tampilkan di folder"), false).clicked()
                            {
                                if let Err(error) = open_in_explorer(&file.path) {
                                    self.error = Some(error);
                                }
                            }
                            if small_button(&mut actions_ui, self.ui_text("Putar"), false).clicked() {
                                open_file(&file.path);
                            }
                        }
                    }
                }
            });
    }

    fn draw_settings_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        if self.state != UiState::Idle {
            egui::Frame::new()
                .stroke(Stroke::new(1.0_f32, WARN))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.ui_text("Pengaturan dikunci selama merekam. Berhenti dulu untuk mengubahnya."))
                            .size(13.0)
                            .color(WARN),
                    );
                });
            ui.add_space(12.0);
        }

        let enabled = self.state == UiState::Idle;
        ui.add_enabled_ui(enabled, |ui| {
            let available_width = ui.available_width();
            let page_width = available_width.min(1080.0);
            // Keep two-column settings cards wide enough for labels and controls.
            // Narrower windows use a single column rather than squeezing the grid.
            let stack_columns = page_width < 920.0;
            // `horizontal_top` keeps every child aligned to the top edge. A plain
            // `horizontal` centres children vertically, and its row is only one
            // control tall, so manually-sized child rects were clipped/offset.
            ui.horizontal_top(|row| {
                row.spacing_mut().item_spacing.x = 0.0;
                row.add_space(((available_width - page_width) * 0.5).max(0.0));
                row.allocate_ui_with_layout(
                    Vec2::new(page_width, 0.0),
                    Layout::top_down(Align::Min),
                    |page| {
                        if stack_columns {
                            settings_card(page, |card| {
                                self.draw_video_settings_group(card);
                                card.add_space(8.0);
                                self.draw_shortcut_settings_group(card);
                            });
                            settings_card(page, |card| self.draw_audio_output_settings_group(card));
                        } else {
                            // Two independent columns of equal width, both top-aligned.
                            let column_gap = 16.0;
                            let column_width =
                                ((page.available_width() - column_gap) * 0.5).floor().max(0.0);
                            page.horizontal_top(|columns| {
                                columns.spacing_mut().item_spacing.x = column_gap;
                                columns.allocate_ui_with_layout(
                                    Vec2::new(column_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |left| {
                                        left.set_width(column_width);
                                        settings_card_matched(left, "video", "audio", |card| {
                                            self.draw_video_settings_group(card);
                                            card.add_space(8.0);
                                            self.draw_shortcut_settings_group(card);
                                        });
                                    },
                                );
                                columns.allocate_ui_with_layout(
                                    Vec2::new(column_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |right| {
                                        right.set_width(column_width);
                                        settings_card_matched(right, "audio", "video", |card| {
                                            self.draw_audio_output_settings_group(card)
                                        });
                                    },
                                );
                            });
                        }
                    },
                );
            });
        });
        self.settings.draw_cursor = self.show_cursor;
    }

    fn draw_video_settings_group(&mut self, ui: &mut egui::Ui) {
        settings_group_title(ui, self.ui_text("Video"));
        let mut settings_changed = false;

        let current_preset = settings_preset_id(&self.settings);
        let mut selected_preset = current_preset.to_owned();
        setting_row_with_tooltip(ui, self.ui_text("Preset"), self.ui_text("Pilih profil berdasarkan kebutuhan. Arahkan kursor ke pilihan untuk melihat detail."), |ui| {
            egui::ComboBox::from_id_salt("set-preset")
                .selected_text(self.ui_text(settings_preset_label(&selected_preset)))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for (id, label, description) in [
                        ("efficient", self.ui_text("Kualitas Efisien"), self.ui_text("H.264 · 1080p · 30 FPS · 5 Mbps. Untuk desktop dan browser.")),
                        ("balanced", self.ui_text("Kualitas Seimbang"), self.ui_text("H.264 · 1080p · 60 FPS · 12 Mbps. Untuk penggunaan umum dan gaming.")),
                        ("high", self.ui_text("Kualitas Tinggi"), self.ui_text("H.264 · 1080p · 60 FPS · 18 Mbps CBR. Untuk adegan dengan banyak gerakan.")),
                        ("compact", self.ui_text("Ukuran Kecil"), self.ui_text("H.265 / HEVC · 1080p · 30 FPS · 4 Mbps. Ukuran lebih kecil; kompatibilitas pemutar bergantung perangkat.")),
                    ] {
                        ui.selectable_value(&mut selected_preset, id.to_owned(), label)
                            .on_hover_text(self.ui_text(description));
                    }
                });
        });

        if selected_preset != current_preset && selected_preset != "custom" {
            let (encoder, fps, bitrate, audio_bitrate, rate_control) = match selected_preset.as_str() {
                "efficient" => ("auto_gpu", 30, 5, 96, "vbr"),
                "balanced" => ("auto_gpu", 60, 12, 160, "vbr"),
                "high" => ("auto_gpu", 60, 18, 192, "cbr"),
                "compact" => ("hevc_mf", 30, 4, 96, "vbr"),
                _ => ("auto_gpu", 60, 12, 160, "vbr"),
            };
            self.settings.rate_control = rate_control.into();
            self.settings.encoder = encoder.into();
            self.encoder_ui = encoder.into();
            self.settings.output_resolution = "1080p".into();
            self.settings.fps = fps;
            self.settings.bitrate_mbps = bitrate;
            self.settings.audio_bitrate_kbps = audio_bitrate;
            self.bitrate_text = bitrate.to_string();
            settings_changed = true;
        }

        let encoder_options = self.encoder_options.clone();
        let selected_encoder_label = encoder_options
            .iter()
            .find(|option| option.id == self.encoder_ui)
            .map(|option| {
                if option.id == "auto_gpu" {
                    self.ui_text("Otomatis")
                } else {
                    option.label
                }
            })
            .unwrap_or(self.ui_text("Tidak tersedia"));
        setting_row_with_tooltip(ui, self.ui_text("Encoder"), self.ui_text("Otomatis memilih encoder yang tersedia. H.264 lebih kompatibel; H.265 / HEVC biasanya menghasilkan berkas lebih kecil."), |ui| {
            egui::ComboBox::from_id_salt("set-encoder")
                .selected_text(selected_encoder_label)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for option in &encoder_options {
                        let option_label = if option.id == "auto_gpu" {
                            self.ui_text("Otomatis")
                        } else {
                            option.label
                        };
                        settings_changed |= ui
                            .selectable_value(
                                &mut self.encoder_ui,
                                option.id.to_owned(),
                                option_label,
                            )
                            .changed();
                    }
                });
        });
        self.settings.encoder = self.encoder_ui.clone();

        setting_row_with_tooltip(ui, self.ui_text("Codec"), self.ui_text("Format kompresi video yang digunakan saat merekam."), |ui| {
            setting_value(ui, self.settings.codec_label());
        });

        let resolution_label = self.ui_text("Resolusi");
        let resolution_source_label = self.ui_text("Sama dengan sumber");
        let resolution_1080_label = self.ui_text("Maks. 1920 × 1080");
        let resolution_720_label = self.ui_text("Maks. 1280 × 720");
        let frame_rate_label = self.ui_text("Frame rate");
        ui.with_layout(Layout::left_to_right(Align::Min), |row| {
            let field_gap = 12.0;
            row.spacing_mut().item_spacing.x = field_gap;
            let field_width = ((row.available_width() - field_gap) * 0.5).max(0.0);
            row.allocate_ui_with_layout(
                Vec2::new(field_width, 60.0),
                Layout::top_down(Align::Min),
                |field| {
                    field.label(RichText::new(resolution_label).size(12.5).color(MUTED))
                        .on_hover_text(self.ui_text("Batas resolusi video hasil rekaman."));
                    egui::ComboBox::from_id_salt("set-resolution")
                        .selected_text(match self.settings.output_resolution.as_str() {
                            "1080p" => resolution_1080_label,
                            "720p" => resolution_720_label,
                            _ => resolution_source_label,
                        })
                        .width(field.available_width())
                        .show_ui(field, |field| {
                            settings_changed |= field.selectable_value(&mut self.settings.output_resolution, "source".into(), resolution_source_label).changed();
                            settings_changed |= field.selectable_value(&mut self.settings.output_resolution, "1080p".into(), resolution_1080_label).changed();
                            settings_changed |= field.selectable_value(&mut self.settings.output_resolution, "720p".into(), resolution_720_label).changed();
                        });
                },
            );
            row.allocate_ui_with_layout(
                Vec2::new(field_width, 60.0),
                Layout::top_down(Align::Min),
                |field| {
                    field.label(RichText::new(frame_rate_label).size(12.5).color(MUTED))
                        .on_hover_text(self.ui_text("Jumlah frame yang direkam setiap detik."));
                    egui::ComboBox::from_id_salt("set-fps")
                        .selected_text(format!("{} FPS", self.settings.fps))
                        .width(field.available_width())
                        .show_ui(field, |field| {
                            settings_changed |= field.selectable_value(&mut self.settings.fps, 30, "30 FPS").changed();
                            settings_changed |= field.selectable_value(&mut self.settings.fps, 60, "60 FPS").changed();
                        });
                },
            );
        });
        ui.add_space(8.0);
        setting_row_with_tooltip(ui, self.ui_text("Mode"), self.ui_text("VBR menghemat ukuran file dengan menyesuaikan bitrate; CBR memakai bitrate tetap sehingga kualitas lebih konsisten."), |ui| {
            egui::ComboBox::from_id_salt("set-rate-control")
                .selected_text(if self.settings.rate_control == "cbr" { "CBR" } else { "VBR" })
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    settings_changed |= ui.selectable_value(&mut self.settings.rate_control, "vbr".into(), "VBR").changed();
                    settings_changed |= ui.selectable_value(&mut self.settings.rate_control, "cbr".into(), "CBR").changed();
                });
        });
        let bitrate_tooltip = self.ui_text("Target bitrate video dalam Mbps.");
        setting_row_with_tooltip(ui, self.ui_text("Bitrate"), self.ui_text("Bitrate lebih tinggi mempertahankan detail pada adegan bergerak, tetapi menghasilkan berkas lebih besar."), |ui| {
            ui.horizontal(|ui| {
                let bitrate_changed = ui
                    .add_sized([90.0, 34.0], egui::TextEdit::singleline(&mut self.bitrate_text))
                    .on_hover_text(bitrate_tooltip)
                    .changed();
                if bitrate_changed {
                    if let Ok(value) = self.bitrate_text.parse::<u32>() {
                        self.settings.bitrate_mbps = value.clamp(2, 100);
                        settings_changed = true;
                    }
                }
                ui.label(RichText::new("Mbps").size(13.0).color(MUTED));
            });
        });

        if settings_changed {
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
        }
    }

    fn draw_audio_output_settings_group(&mut self, ui: &mut egui::Ui) {
        settings_group_title(ui, self.ui_text("Audio"));
        let mut settings_changed = false;
        setting_row_with_tooltip(ui, self.ui_text("Codec"), self.ui_text("Format kompresi audio yang digunakan saat merekam."), |ui| {
            setting_value(ui, "AAC");
        });
        setting_row_with_tooltip(
            ui,
            self.ui_text("Bitrate"),
            self.ui_text("Bitrate audio yang lebih tinggi mempertahankan detail suara, tetapi menambah ukuran file."),
            |ui| {
                egui::ComboBox::from_id_salt("set-audio-bitrate")
                    .selected_text(format!("{} kbps", self.settings.audio_bitrate_kbps))
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for bitrate in [96, 128, 160, 192, 256, 320] {
                            settings_changed |= ui.selectable_value(
                                &mut self.settings.audio_bitrate_kbps,
                                bitrate,
                                format!("{bitrate} kbps"),
                            ).changed();
                        }
                    });
            },
        );
        setting_row_with_tooltip(ui, self.ui_text("Track"), self.ui_text("Mikrofon dan suara sistem digabung dalam satu track audio."), |ui| {
            setting_value(ui, self.ui_text("Campuran · 1 track"));
        });
        if settings_changed {
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
        }

        ui.add_space(12.0);
        settings_group_title(ui, self.ui_text("Keluaran"));
        setting_row_with_tooltip(ui, self.ui_text("Format"), self.ui_text("Format video hasil rekaman."), |ui| {
            setting_value(ui, "MP4");
        });
        let folder_dialog_title = self.ui_text("Pilih folder penyimpanan");
        setting_row_with_tooltip(ui, self.ui_text("Folder"), self.ui_text("Lokasi penyimpanan rekaman. Klik jalur untuk membukanya."), |ui| {
            let folder_path = PathBuf::from(&self.settings.output_dir);
            let folder_label = self.settings.output_dir.clone();
            const CHANGE_BUTTON_WIDTH: f32 = 74.0;
            let path_button_width = (ui.available_width() - CHANGE_BUTTON_WIDTH - ui.spacing().item_spacing.x).max(80.0);
            ui.horizontal(|ui| {
                let address = ui
                    .add_sized(
                        [path_button_width, 34.0],
                        egui::Button::new(RichText::new(&folder_label).size(12.5).color(TEXT))
                            .fill(SURFACE2)
                            .stroke(Stroke::new(1.0_f32, LINE))
                            .corner_radius(egui::CornerRadius::same(6)),
                    )
                    .on_hover_text(&folder_label);
                if address.clicked() {
                    if let Err(error) = open_in_explorer(&folder_path) {
                        self.error = Some(error);
                    }
                }
                if ui
                    .add_sized(
                        [CHANGE_BUTTON_WIDTH, 34.0],
                        egui::Button::new(RichText::new(self.ui_text("Ubah")).size(12.5).color(TEXT))
                            .fill(SURFACE2)
                            .stroke(Stroke::new(1.0_f32, LINE))
                            .corner_radius(egui::CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    match pick_output_directory(&folder_path, folder_dialog_title) {
                        Ok(Some(path)) => {
                            self.settings.output_dir = path.to_string_lossy().into_owned();
                            if let Err(error) = save_settings(&self.settings) {
                                self.error = Some(error);
                            }
                            self.system_stats.refresh(&self.settings.output_dir);
                        }
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
            });
        });
        let mut filename_changed = false;
        let filename_example = if self.settings.language == "en" {
            "Example: Kaptur_{date}_{time}"
        } else {
            "Contoh: Kaptur_{tanggal}_{jam}"
        };
        setting_row_with_tooltip(ui, self.ui_text("Nama berkas"), self.ui_text("Gunakan {tanggal} dan {jam} sebagai placeholder. Ekstensi ditambahkan otomatis."), |ui| {
            let width = ui.available_width();
            filename_changed = ui
                .add_sized(
                    [width, 34.0],
                    egui::TextEdit::singleline(&mut self.settings.filename_template),
                )
                .on_hover_text(filename_example)
                .changed();
        });
        if filename_changed {
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
        }

        ui.add_space(12.0);
        settings_group_title(ui, self.ui_text("Umum"));
        let mut language_changed = false;
        setting_row_with_tooltip(
            ui,
            self.ui_text("Bahasa"),
            self.ui_text("Pilih bahasa antarmuka aplikasi."),
            |ui| {
                egui::ComboBox::from_id_salt("set-language")
                    .selected_text(if self.settings.language == "en" { "English" } else { "Indonesia" })
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        language_changed |= ui.selectable_value(&mut self.settings.language, "id".into(), "Indonesia").changed();
                        language_changed |= ui.selectable_value(&mut self.settings.language, "en".into(), "English").changed();
                    });
            },
        );
        if language_changed {
            if self.settings.language == "en" {
                self.settings.filename_template = self.settings.filename_template
                    .replace("{tanggal}", "{date}")
                    .replace("{jam}", "{time}");
            } else {
                self.settings.filename_template = self.settings.filename_template
                    .replace("{date}", "{tanggal}")
                    .replace("{time}", "{jam}");
            }
            if let Err(error) = save_settings(&self.settings) {
                self.error = Some(error);
            }
        }
    }

    fn draw_shortcut_settings_group(&mut self, ui: &mut egui::Ui) {
        let section_label = self.ui_text("Pintasan keyboard");
        let start_stop_label = self.ui_text("Mulai / berhenti");
        let pause_resume_label = self.ui_text("Jeda / lanjutkan");
        settings_group_title(ui, section_label);

        // The whole shortcut row is ONE rectangle of fixed height, allocated
        // from the parent. Both columns are cut out of that same rectangle, so
        // they share the exact same top edge and the same internal offsets
        // (label, gap, button). Nothing here depends on the parent's layout
        // direction or on how tall either column's content turns out to be.
        const LABEL_H: f32 = 16.0;
        const LABEL_GAP: f32 = 5.0;
        const BUTTON_H: f32 = 34.0;
        let total_width = ui.available_width().max(0.0);
        let column_width = ((total_width - 12.0) * 0.5).floor().max(0.0);
        let (row_rect, _) = ui.allocate_exact_size(
            Vec2::new(total_width, LABEL_H + LABEL_GAP + BUTTON_H),
            Sense::hover(),
        );
        let column_size = Vec2::new(column_width, row_rect.height());
        let left_rect = Rect::from_min_size(row_rect.min, column_size);
        // Right column is flush with the right edge, like every other control.
        let right_rect = Rect::from_min_size(
            Pos2::new(row_rect.right() - column_width, row_rect.top()),
            column_size,
        );
        self.draw_shortcut_setting_cell(ui, left_rect, ShortcutAction::StartStop, start_stop_label);
        self.draw_shortcut_setting_cell(ui, right_rect, ShortcutAction::PauseResume, pause_resume_label);

        if let Some(message) = self.shortcut_capture_message.as_deref() {
            ui.add_space(6.0);
            ui.label(RichText::new(message).size(12.0).color(WARN));
        }
        ui.add_space(10.0);
    }

    /// One shortcut column (label above a button), drawn inside `rect`.
    fn draw_shortcut_setting_cell(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        action: ShortcutAction,
        label: &str,
    ) {
        const LABEL_H: f32 = 16.0;
        const LABEL_GAP: f32 = 5.0;
        const BUTTON_H: f32 = 34.0;
        let current = match action {
            ShortcutAction::StartStop => self.settings.start_stop_shortcut.clone(),
            ShortcutAction::PauseResume => self.settings.pause_resume_shortcut.clone(),
        };
        let capturing = self.shortcut_capture == Some(action);
        let button_text = if capturing {
            self.ui_text("Tekan kombinasi... (Esc batal)").to_owned()
        } else {
            format!("{current}  ·  {}", self.ui_text("Edit"))
        };
        let hover_text = if capturing {
            self.ui_text("Tekan kombinasi maksimal 3 tombol. Esc untuk membatalkan.")
        } else {
            self.ui_text("Klik untuk mengganti pintasan keyboard.")
        };

        // Label and button are placed at explicit rectangles (`put`), so their
        // positions come only from `rect`, never from the layout cursor.
        let label_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), LABEL_H));
        ui.put(
            label_rect,
            egui::Label::new(RichText::new(label).size(13.0).color(MUTED)).halign(Align::Min),
        );
        let button_rect = Rect::from_min_size(
            rect.min + Vec2::new(0.0, LABEL_H + LABEL_GAP),
            Vec2::new(rect.width(), BUTTON_H),
        );
        let response = ui
            .put(
                button_rect,
                egui::Button::new(RichText::new(button_text).size(12.0)),
            )
            .on_hover_text(hover_text);
        if response.clicked() {
            self.shortcut_capture = Some(action);
            self.shortcut_capture_message = None;
        }
    }

    fn draw_statusbar(&self, ui: &mut egui::Ui, rect: Rect) {
        ui.set_clip_rect(rect);
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(22.0, 6.0);
            let (dot, status) = match self.state {
                UiState::Recording => (REC_DOT, self.ui_text("Merekam")),
                UiState::Paused => (WARN, self.ui_text("Dijeda")),
                UiState::Starting => (WARN, self.ui_text("Menyiapkan")),
                UiState::Stopping => (WARN, self.ui_text("Menyimpan")),
                UiState::Idle => (OK, self.ui_text("Siap merekam")),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.0, dot);
                ui.label(RichText::new(status).size(12.0).strong().color(TEXT));
            });
            let encoder_label = if self.settings.encoder == "auto_gpu" {
                self.ui_text("Otomatis")
            } else {
                self.settings.encoder_label()
            };
            footer_stat(ui, self.ui_text("Encoder"), encoder_label);
            footer_stat(ui, "GPU", &self.system_stats.gpu_label());
            footer_stat(ui, "CPU", &self.system_stats.cpu_label());
            footer_stat(ui, self.ui_text("Ruang disk"), &self.system_stats.disk_label());
        });
    }
}

fn parse_shortcut(value: &str) -> Option<ParsedShortcut> {
    let mut key = None;
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;

    for part in value.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ if key.is_none() => key = egui::Key::from_name(part),
            _ => return None,
        }
    }

    let key = key?;
    if ctrl as usize + alt as usize + shift as usize > 2 {
        return None;
    }
    Some(ParsedShortcut {
        key,
        ctrl,
        alt,
        shift,
    })
}

fn append_audio_monitor_error(error: &mut Option<String>, label: &str, detail: String) {
    let message = format!("{label}: {detail}");
    *error = Some(match error.take() {
        Some(previous) => format!("{previous}  |  {message}"),
        None => message,
    });
}

fn read_monitor_level(
    monitor: &mut Option<AudioCapture>,
    label: &str,
    error: &mut Option<String>,
    current: f32,
) -> f32 {
    let level = monitor
        .as_ref()
        .map(AudioCapture::take_peak)
        .unwrap_or_default();
    let finished = monitor
        .as_ref()
        .map(AudioCapture::is_finished)
        .unwrap_or(false);
    if finished {
        if let Some(mut monitor) = monitor.take() {
            if let Err(detail) = monitor.stop() {
                append_audio_monitor_error(error, label, detail);
            }
        }
    }

    if level >= current {
        level
    } else {
        (current * 0.72).max(level)
    }
}

fn preview_retry_delay(attempt: u32) -> Duration {
    Duration::from_secs(1_u64 << attempt.saturating_sub(1).min(4))
}

fn preview_display_size(
    available_width: f32,
    max_height: f32,
    aspect_ratio: f32,
    constrain_height: bool,
) -> Vec2 {
    let aspect_ratio = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
        aspect_ratio
    } else {
        16.0 / 9.0
    };
    let width = if constrain_height {
        available_width.min(max_height * aspect_ratio)
    } else {
        available_width
    };
    Vec2::new(width, width / aspect_ratio)
}

fn record_panel_rects(content_rect: Rect) -> (Rect, Rect, Rect) {
    let source_width = content_rect.width() * 0.18;
    let center_width = content_rect.width() * 0.60;
    let group_left = content_rect.left();
    let source_rect = Rect::from_min_max(
        Pos2::new(group_left, content_rect.top()),
        Pos2::new(group_left + source_width, content_rect.bottom()),
    );
    let center_rect = Rect::from_min_max(
        Pos2::new(source_rect.right(), content_rect.top()),
        Pos2::new(source_rect.right() + center_width, content_rect.bottom()),
    );
    let audio_rect = Rect::from_min_max(
        Pos2::new(center_rect.right(), content_rect.top()),
        Pos2::new(content_rect.right(), content_rect.bottom()),
    );
    (source_rect, center_rect, audio_rect)
}

fn proportional_panel_margin(rect: Rect, horizontal_fraction: f32) -> egui::Margin {
    let horizontal = (rect.width() * horizontal_fraction).round() as i8;
    let vertical = (rect.height() * 0.02).round() as i8;
    egui::Margin::symmetric(horizontal, vertical)
}

#[cfg(test)]
mod preview_retry_tests {
    use super::{
        compact_window_label, global_hotkey_binding, preview_display_size, preview_retry_delay,
        proportional_panel_margin, record_panel_rects, fit_thumbnail_rgb,
        LIBRARY_THUMBNAIL_HEIGHT, LIBRARY_THUMBNAIL_WIDTH,
    };
    use crate::global_hotkeys;
    use eframe::egui::{Pos2, Rect, Vec2};
    use std::time::Duration;

    #[test]
    fn long_window_labels_are_compacted_without_breaking_unicode() {
        assert_eq!(compact_window_label("brave.exe · Optimasi Perekaman", 18), "brave.exe · Optim…");
        assert_eq!(compact_window_label("Jendela", 18), "Jendela");
        assert_eq!(compact_window_label("Teks panjang", 1), "…");
    }

    #[test]
    fn preview_retry_uses_capped_exponential_backoff() {
        assert_eq!(preview_retry_delay(1), Duration::from_secs(1));
        assert_eq!(preview_retry_delay(2), Duration::from_secs(2));
        assert_eq!(preview_retry_delay(5), Duration::from_secs(16));
        assert_eq!(preview_retry_delay(10), Duration::from_secs(16));
    }

    #[test]
    fn default_shortcuts_map_to_global_function_keys() {
        assert_eq!(
            global_hotkey_binding("F9").unwrap(),
            Some(global_hotkeys::Binding {
                virtual_key: 0x78,
                modifiers: 0,
            })
        );
        assert_eq!(
            global_hotkey_binding("Ctrl+F10").unwrap(),
            Some(global_hotkeys::Binding {
                virtual_key: 0x79,
                modifiers: global_hotkeys::MOD_CONTROL,
            })
        );
    }

    #[test]
    fn preview_keeps_source_aspect_ratio_when_height_limited() {
        let size = preview_display_size(960.0, 480.0, 16.0 / 9.0, true);
        assert!(size.x <= 960.0);
        assert!(size.y <= 480.0);
        assert!((size.x / size.y - 16.0 / 9.0).abs() < 0.001);
    }

    #[test]
    fn invalid_preview_aspect_ratio_uses_widescreen_fallback() {
        let size = preview_display_size(960.0, 480.0, 0.0, true);
        assert!((size.x / size.y - 16.0 / 9.0).abs() < 0.001);
    }

    #[test]
    fn record_panels_fill_the_viewport_using_proportional_widths() {
        let content = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 900.0));
        let (source, center, audio) = record_panel_rects(content);
        assert!((source.right() - center.left()).abs() < 0.001);
        assert!((center.right() - audio.left()).abs() < 0.001);
        assert_eq!(source.left(), content.left());
        assert_eq!(audio.right(), content.right());
        assert!((source.width() / content.width() - 0.18).abs() < 0.001);
        assert!((center.width() / content.width() - 0.60).abs() < 0.001);
        assert!((audio.width() / content.width() - 0.22).abs() < 0.001);
    }

    #[test]
    fn record_panel_proportions_remain_consistent_at_narrower_widths() {
        let content = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let (source, center, audio) = record_panel_rects(content);
        assert!((source.width() / content.width() - 0.18).abs() < 0.001);
        assert!((center.width() / content.width() - 0.60).abs() < 0.001);
        assert!((audio.width() / content.width() - 0.22).abs() < 0.001);
    }

    #[test]
    fn thumbnail_rgba_to_rgb_conversion_returns_expected_dimensions() {
        let source = image::RgbaImage::from_pixel(16, 9, image::Rgba([12, 34, 56, 78]));
        let pixels = fit_thumbnail_rgb(&source);
        assert_eq!(
            pixels.len(),
            (LIBRARY_THUMBNAIL_WIDTH * LIBRARY_THUMBNAIL_HEIGHT * 3) as usize
        );
        assert!(pixels
            .chunks_exact(3)
            .all(|pixel| pixel[0] == 12 && pixel[1] == 34 && pixel[2] == 56));
    }

    #[test]
    fn panel_insets_scale_with_column_dimensions() {
        let small = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 500.0));
        let large = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 1000.0));
        let small_margin = proportional_panel_margin(small, 0.03);
        let large_margin = proportional_panel_margin(large, 0.03);
        assert_eq!(large_margin.left, small_margin.left * 2);
        assert_eq!(large_margin.top, small_margin.top * 2);
    }
}

fn format_shortcut(shortcut: ParsedShortcut) -> String {
    let mut parts = Vec::with_capacity(4);
    if shortcut.ctrl {
        parts.push("Ctrl");
    }
    if shortcut.alt {
        parts.push("Alt");
    }
    if shortcut.shift {
        parts.push("Shift");
    }
    parts.push(shortcut.key.name());
    parts.join("+")
}

fn global_hotkey_binding(value: &str) -> Result<Option<global_hotkeys::Binding>, String> {
    let Some(shortcut) = parse_shortcut(value) else {
        return Ok(None);
    };
    let Some(virtual_key) = virtual_key_for_key(shortcut.key) else {
        return Err(format!(
            "Tombol {} belum didukung sebagai pintasan global.",
            shortcut.key.name()
        ));
    };
    let modifiers = (if shortcut.ctrl {
        global_hotkeys::MOD_CONTROL
    } else {
        0
    }) | (if shortcut.alt {
        global_hotkeys::MOD_ALT
    } else {
        0
    }) | (if shortcut.shift {
        global_hotkeys::MOD_SHIFT
    } else {
        0
    });
    Ok(Some(global_hotkeys::Binding {
        virtual_key,
        modifiers,
    }))
}

fn virtual_key_for_key(key: egui::Key) -> Option<u32> {
    let name = key.name();
    if name.len() == 1 {
        let character = name.as_bytes()[0].to_ascii_uppercase();
        if character.is_ascii_alphanumeric() {
            return Some(u32::from(character));
        }
    }
    if let Some(number) = name
        .strip_prefix('F')
        .and_then(|value| value.parse::<u32>().ok())
    {
        if (1..=24).contains(&number) {
            return Some(0x70 + number - 1);
        }
    }
    match name {
        "Escape" => Some(0x1B),
        "Tab" => Some(0x09),
        "Backspace" => Some(0x08),
        "Enter" => Some(0x0D),
        "Space" => Some(0x20),
        "Insert" => Some(0x2D),
        "Delete" => Some(0x2E),
        "Home" => Some(0x24),
        "End" => Some(0x23),
        "PageUp" => Some(0x21),
        "PageDown" => Some(0x22),
        "Up" => Some(0x26),
        "Down" => Some(0x28),
        "Left" => Some(0x25),
        "Right" => Some(0x27),
        "Colon" | "Semicolon" => Some(0xBA),
        "Plus" | "Equals" => Some(0xBB),
        "Comma" => Some(0xBC),
        "Minus" => Some(0xBD),
        "Period" => Some(0xBE),
        "Slash" | "Questionmark" => Some(0xBF),
        "Backtick" => Some(0xC0),
        "OpenBracket" | "OpenCurlyBracket" => Some(0xDB),
        "Backslash" | "Pipe" => Some(0xDC),
        "CloseBracket" | "CloseCurlyBracket" => Some(0xDD),
        "Quote" => Some(0xDE),
        "Cut" => Some(0xE3),
        "Copy" => Some(0xE2),
        "Paste" => Some(0xE4),
        _ => None,
    }
}

fn rect_child(parent: &mut egui::Ui, rect: Rect, id: &'static str, layout: Layout) -> egui::Ui {
    let mut child = parent.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(layout),
    );
    child.set_clip_rect(rect);
    child
}

impl eframe::App for KapturApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        self.poll_area_selection();
        self.poll_preview(ctx);
        self.poll_thumbnails(ctx);
        self.poll_durations(ctx);
        let capture_was_active = self.poll_shortcut_capture(ctx);
        self.update_global_hotkeys();
        self.handle_hotkeys(capture_was_active);
        self.poll_recording_countdown(ctx);
        self.update_audio_monitoring(ctx);
        self.system_stats.refresh(&self.settings.output_dir);

        // Single root panel + independent, absolutely-positioned child UIs.
        // new_child does not advance the parent's layout cursor, so the footer
        // cannot push the content off-screen or cover it.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(0)),
            )
            .show(ctx, |root| {
                let screen = root.max_rect();
                let compact = screen.width() <= 980.0;
                // Fill the actual native viewport. The old 24px DESK margin
                // created an unnecessary black frame around the application.
                let window_rect = screen;
                let radius = 0;

                let title_rect = Rect::from_min_max(
                    window_rect.left_top(),
                    Pos2::new(
                        window_rect.right(),
                        (window_rect.top() + 44.0).min(window_rect.bottom()),
                    ),
                );
                let status_rect = Rect::from_min_max(
                    Pos2::new(
                        window_rect.left(),
                        (window_rect.bottom() - 32.0).max(window_rect.top()),
                    ),
                    window_rect.right_bottom(),
                );
                let content_rect = Rect::from_min_max(
                    Pos2::new(window_rect.left(), title_rect.bottom()),
                    Pos2::new(window_rect.right(), status_rect.top()),
                );

                // Backgrounds first; content child UIs are painted after these.
                let painter = root.painter();
                painter.rect_filled(window_rect, egui::CornerRadius::same(radius), BG);
                painter.rect_filled(title_rect, egui::CornerRadius::same(0), SURFACE);
                painter.line_segment(
                    [title_rect.left_bottom(), title_rect.right_bottom()],
                    Stroke::new(1.0_f32, LINE),
                );
                painter.rect_filled(status_rect, egui::CornerRadius::same(0), SURFACE);
                painter.line_segment(
                    [status_rect.left_top(), status_rect.right_top()],
                    Stroke::new(1.0_f32, LINE),
                );

                let mut title_ui = rect_child(
                    root,
                    title_rect,
                    "kaptur-titlebar-content",
                    Layout::left_to_right(Align::Center),
                );
                self.draw_titlebar(&mut title_ui, title_rect, compact);

                let mut status_ui = rect_child(
                    root,
                    status_rect,
                    "kaptur-status-content",
                    Layout::left_to_right(Align::Center),
                );
                self.draw_statusbar(&mut status_ui, status_rect);

                if self.page == Page::Record {
                    if compact {
                        let mut content_ui = rect_child(
                            root,
                            content_rect,
                            "kaptur-record-compact",
                            Layout::top_down(Align::Min),
                        );
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(&mut content_ui, |ui| {
                                egui::Frame::new()
                                    .fill(BG)
                                    .inner_margin(egui::Margin::same(16))
                                    .show(ui, |ui| self.draw_source_column(ui));

                                ui.add_space(1.0);
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(ui.min_rect().left(), ui.cursor().top()),
                                        Pos2::new(ui.min_rect().right(), ui.cursor().top()),
                                    ],
                                    Stroke::new(1.0_f32, LINE),
                                );

                                egui::Frame::new()
                                    .fill(BG)
                                    .inner_margin(egui::Margin::same(16))
                                    .show(ui, |ui| self.draw_record_center(ui));

                                ui.add_space(1.0);
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(ui.min_rect().left(), ui.cursor().top()),
                                        Pos2::new(ui.min_rect().right(), ui.cursor().top()),
                                    ],
                                    Stroke::new(1.0_f32, LINE),
                                );

                                egui::Frame::new()
                                    .fill(BG)
                                    .inner_margin(egui::Margin::same(16))
                                    .show(ui, |ui| self.draw_audio_column(ui));
                            });
                    } else {
                        let (source_rect, center_rect, audio_rect) =
                            record_panel_rects(content_rect);

                        let mut source_ui = rect_child(
                            root,
                            source_rect,
                            "kaptur-source-column",
                            Layout::top_down(Align::Min),
                        );
                        egui::Frame::new()
                            .fill(BG)
                            .inner_margin(proportional_panel_margin(source_rect, 0.03))
                            .show(&mut source_ui, |ui| self.draw_source_column(ui));

                        let mut center_ui = rect_child(
                            root,
                            center_rect,
                            "kaptur-center-column",
                            Layout::top_down(Align::Min),
                        );
                        egui::Frame::new()
                            .fill(BG)
                            .inner_margin(proportional_panel_margin(center_rect, 0.03))
                            .show(&mut center_ui, |ui| self.draw_record_center(ui));

                        let mut audio_ui = rect_child(
                            root,
                            audio_rect,
                            "kaptur-audio-column",
                            Layout::top_down(Align::Min),
                        );
                        egui::Frame::new()
                            .fill(BG)
                            .inner_margin(proportional_panel_margin(audio_rect, 0.03))
                            .show(&mut audio_ui, |ui| self.draw_audio_column(ui));

                        root.painter().line_segment(
                            [
                                Pos2::new(source_rect.right(), content_rect.top()),
                                Pos2::new(source_rect.right(), content_rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, LINE),
                        );
                        root.painter().line_segment(
                            [
                                Pos2::new(audio_rect.left(), content_rect.top()),
                                Pos2::new(audio_rect.left(), content_rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, LINE),
                        );
                    }
                } else {
                    let mut page_ui = rect_child(
                        root,
                        content_rect,
                        "kaptur-secondary-page",
                        Layout::top_down(Align::Min),
                    );
                    // The scroll bar belongs at the window edge; the 24 px
                    // margins live INSIDE the scrolled area so left and right
                    // gutters stay symmetric in windowed and maximized modes.
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(&mut page_ui, |ui| {
                            egui::Frame::new()
                                .fill(BG)
                                .inner_margin(egui::Margin::symmetric(24, 0))
                                .show(ui, |ui| {
                                    if self.page == Page::Library {
                                        self.draw_library_page(ui);
                                    } else {
                                        self.draw_settings_page(ui);
                                    }
                                });
                        });
                }
            });

        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

impl Drop for KapturApp {
    fn drop(&mut self) {
        if matches!(
            self.state,
            UiState::Recording | UiState::Paused | UiState::Starting
        ) {
            let _ = self.command_tx.send(RecorderCommand::Stop);
        }
        self.save();
    }
}

fn semibold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("KapturSemibold".into()))
}

fn paint_library_thumbnail(
    painter: &egui::Painter,
    thumb: Rect,
    texture: Option<&egui::TextureHandle>,
) {
    painter.rect_filled(thumb, egui::CornerRadius::same(4), SURFACE2);
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            thumb,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Neutral, clearly generic fallback; never pretend to be a video frame.
        let center = thumb.center();
        let triangle = vec![
            Pos2::new(center.x - 5.0, center.y - 8.0),
            Pos2::new(center.x + 8.0, center.y),
            Pos2::new(center.x - 5.0, center.y + 8.0),
        ];
        painter.add(Shape::convex_polygon(triangle, MUTED, Stroke::NONE));
        painter.text(
            Pos2::new(thumb.left() + 6.0, thumb.bottom() - 5.0),
            Align2::LEFT_BOTTOM,
            "VIDEO",
            FontId::proportional(8.0),
            TEXT,
        );
    }
    painter.rect_stroke(
        thumb,
        egui::CornerRadius::same(4),
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
}

fn footer_stat(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(RichText::new(label).size(12.0).color(MUTED));
        ui.label(RichText::new(value).size(12.0).strong().color(TEXT));
    });
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(13.0).strong().color(MUTED));
    ui.add_space(10.0);
}

fn mode_button(
    ui: &mut egui::Ui,
    mode: SourceMode,
    selected: SourceMode,
    title: &str,
    subtitle: &str,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
    let active = mode == selected;
    let fill = if active {
        SURFACE
    } else if response.hovered() {
        SURFACE2
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(8),
        Stroke::new(1.0_f32, if active { ACCENT } else { Color32::TRANSPARENT }),
        StrokeKind::Inside,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let icon_color = if active { ACCENT } else { MUTED };
    draw_source_icon(
        ui.painter(),
        rect.left_top() + Vec2::new(13.0, 22.0),
        mode,
        icon_color,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.top() + 19.0),
        Align2::LEFT_CENTER,
        title,
        semibold_font(14.0),
        TEXT,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.top() + 38.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(12.0),
        MUTED,
    );
    response.clicked()
}

fn draw_source_icon(p: &egui::Painter, top_left: Pos2, mode: SourceMode, color: Color32) {
    match mode {
        SourceMode::Full => {
            let r = Rect::from_min_size(top_left, Vec2::new(18.0, 13.0));
            p.rect_stroke(
                r,
                egui::CornerRadius::same(2),
                Stroke::new(1.6_f32, color),
                StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(top_left.x + 5.0, top_left.y + 17.0),
                    Pos2::new(top_left.x + 13.0, top_left.y + 17.0),
                ],
                Stroke::new(1.6_f32, color),
            );
            p.line_segment(
                [
                    Pos2::new(top_left.x + 9.0, top_left.y + 13.0),
                    Pos2::new(top_left.x + 9.0, top_left.y + 17.0),
                ],
                Stroke::new(1.6_f32, color),
            );
        }
        SourceMode::Window => {
            let r = Rect::from_min_size(top_left, Vec2::new(18.0, 15.0));
            p.rect_stroke(
                r,
                egui::CornerRadius::same(2),
                Stroke::new(1.6_f32, color),
                StrokeKind::Inside,
            );
            p.line_segment(
                [
                    Pos2::new(top_left.x, top_left.y + 4.5),
                    Pos2::new(top_left.x + 18.0, top_left.y + 4.5),
                ],
                Stroke::new(1.4_f32, color),
            );
        }
        SourceMode::Region => {
            let x = top_left.x;
            let y = top_left.y;
            let s = Stroke::new(1.8_f32, color);
            p.line_segment([Pos2::new(x, y + 7.0), Pos2::new(x, y + 1.0)], s);
            p.line_segment([Pos2::new(x, y + 1.0), Pos2::new(x + 6.0, y + 1.0)], s);
            p.line_segment(
                [Pos2::new(x + 12.0, y + 1.0), Pos2::new(x + 18.0, y + 1.0)],
                s,
            );
            p.line_segment(
                [Pos2::new(x + 18.0, y + 1.0), Pos2::new(x + 18.0, y + 7.0)],
                s,
            );
            p.line_segment([Pos2::new(x, y + 11.0), Pos2::new(x, y + 17.0)], s);
            p.line_segment([Pos2::new(x, y + 17.0), Pos2::new(x + 6.0, y + 17.0)], s);
            p.line_segment(
                [Pos2::new(x + 12.0, y + 17.0), Pos2::new(x + 18.0, y + 17.0)],
                s,
            );
            p.line_segment(
                [Pos2::new(x + 18.0, y + 17.0), Pos2::new(x + 18.0, y + 11.0)],
                s,
            );
        }
    }
}

fn field_value(ui: &mut egui::Ui, value: &str) {
    let width = ui.available_width();
    let horizontal_margin = (width * 0.03).round() as i8;
    let inner_width = (width - f32::from(horizontal_margin) * 2.0).max(0.0);
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(horizontal_margin, 8))
        .show(ui, |ui| {
            ui.set_width(inner_width);
            ui.add(egui::Label::new(RichText::new(value).size(12.5).color(TEXT)).wrap());
        });
}

fn summary_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.add_sized(
            [84.0, 20.0],
            egui::Label::new(RichText::new(label).size(12.0).color(MUTED)),
        );
        ui.add(egui::Label::new(RichText::new(value).size(12.0).color(TEXT)).wrap());
    });
    ui.add_space(4.0);
}

fn summary_path_row(ui: &mut egui::Ui, label: &str, folder_name: &str, full_path: &str) {
    ui.horizontal_top(|ui| {
        ui.add_sized(
            [84.0, 20.0],
            egui::Label::new(RichText::new(label).size(12.0).color(MUTED)),
        );
        ui.add(
            egui::Label::new(RichText::new(folder_name).size(12.0).color(TEXT))
                .wrap()
                .sense(Sense::hover()),
        )
        .on_hover_text(full_path);
    });
    ui.add_space(4.0);
}

#[derive(Clone, Copy)]
enum AudioChannelIcon {
    Microphone,
    Speaker,
}

fn draw_audio_channel(
    ui: &mut egui::Ui,
    label: &str,
    icon: AudioChannelIcon,
    device_id_key: &'static str,
    device_label: &str,
    unavailable_label: &str,
    selected_device_id: &mut Option<String>,
    devices: &[AudioEndpoint],
    gain_db: &mut f32,
    muted: &mut bool,
    level: f32,
    configurable: bool,
) -> bool {
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let icon_rect = Rect::from_min_size(
        Pos2::new(header.left(), header.center().y - 9.0),
        Vec2::splat(18.0),
    );
    draw_audio_icon(ui.painter(), icon_rect, icon, MUTED);
    ui.painter().text(
        Pos2::new(header.left() + 26.0, header.center().y),
        Align2::LEFT_CENTER,
        label,
        semibold_font(14.0),
        TEXT,
    );

    let mute_rect = Rect::from_min_size(
        Pos2::new(header.right() - 32.0, header.top()),
        Vec2::splat(32.0),
    );
    ui.painter().rect_filled(
        mute_rect,
        egui::CornerRadius::same(6),
        if *muted {
            Color32::from_rgb(63, 39, 43)
        } else {
            SURFACE
        },
    );
    ui.painter().rect_stroke(
        mute_rect,
        egui::CornerRadius::same(6),
        Stroke::new(
            1.0_f32,
            if *muted {
                Color32::from_rgb(151, 70, 76)
            } else {
                LINE
            },
        ),
        StrokeKind::Inside,
    );
    let mute_response = ui.interact(
        mute_rect,
        ui.make_persistent_id((label, "mute")),
        if configurable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    draw_audio_icon(
        ui.painter(),
        Rect::from_center_size(mute_rect.center(), Vec2::splat(18.0)),
        icon,
        if *muted {
            Color32::from_rgb(255, 125, 125)
        } else {
            MUTED
        },
    );
    if *muted {
        ui.painter().line_segment(
            [
                Pos2::new(mute_rect.center().x - 6.0, mute_rect.center().y + 6.0),
                Pos2::new(mute_rect.center().x + 6.0, mute_rect.center().y - 6.0),
            ],
            Stroke::new(1.5_f32, Color32::from_rgb(255, 125, 125)),
        );
    }
    let mut changed = false;
    if mute_response.clicked() && configurable {
        *muted = !*muted;
        changed = true;
    }

    ui.add_space(8.0);
    let device_changed = draw_audio_device_dropdown(
        ui,
        device_id_key,
        device_label,
        unavailable_label,
        selected_device_id,
        devices,
        configurable,
    );
    changed |= device_changed;
    ui.add_space(10.0);
    draw_audio_meter(ui, level);
    ui.add_space(3.0);
    draw_audio_scale(ui);
    ui.add_space(8.0);

    let slider_width = (ui.available_width() - 62.0).max(40.0);
    let gain_changed = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let slider_response = ui.add_enabled_ui(configurable, |ui| {
            ui.add_sized(
                [slider_width, 20.0],
                egui::Slider::new(gain_db, -30.0..=12.0)
                    .step_by(1.0)
                    .show_value(false),
            )
        });
        ui.add_sized(
            [52.0, 20.0],
            egui::Label::new(
                RichText::new(format!("{gain_db:.0} dB"))
                    .size(12.0)
                    .color(MUTED),
            )
            .halign(Align::RIGHT),
        );
        slider_response.inner.changed()
    });
    changed |= gain_changed.inner;

    ui.add_space(16.0);
    let divider_y = ui.cursor().top();
    ui.painter().line_segment(
        [
            Pos2::new(ui.min_rect().left(), divider_y),
            Pos2::new(ui.min_rect().right(), divider_y),
        ],
        Stroke::new(1.0_f32, LINE),
    );
    ui.add_space(16.0);
    changed
}

fn draw_audio_device_dropdown(
    ui: &mut egui::Ui,
    id: &'static str,
    default_label: &str,
    unavailable_label: &str,
    selected_device_id: &mut Option<String>,
    devices: &[AudioEndpoint],
    enabled: bool,
) -> bool {
    let selected_text = selected_audio_device_name(selected_device_id, devices, default_label, unavailable_label);
    let mut changed = false;
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(selected_text)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(selected_device_id, None, default_label)
                    .changed();
                for device in devices {
                    changed |= ui
                        .selectable_value(selected_device_id, Some(device.id.clone()), &device.name)
                        .changed();
                }
            });
    });
    changed
}

fn selected_audio_device_name<'a>(
    selected_id: &Option<String>,
    devices: &'a [AudioEndpoint],
    default_label: &'a str,
    unavailable_label: &'a str,
) -> &'a str {
    match selected_id {
        None => default_label,
        Some(id) => devices
            .iter()
            .find(|device| &device.id == id)
            .map(|device| device.name.as_str())
            .unwrap_or(unavailable_label),
    }
}

fn draw_audio_meter(ui: &mut egui::Ui, level: f32) {
    const SEGMENTS: usize = 30;
    const GAP: f32 = 2.0;
    const HEIGHT: f32 = 10.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
    let segment_width = ((width - GAP * (SEGMENTS - 1) as f32) / SEGMENTS as f32).max(0.0);
    let db = if level > 0.000_001 {
        (20.0 * level.log10()).max(-60.0)
    } else {
        -60.0
    };
    let active_segments = (((db + 60.0) / 60.0) * SEGMENTS as f32).round() as usize;
    for index in 0..SEGMENTS {
        let left = rect.left() + index as f32 * (segment_width + GAP);
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(left, rect.top()),
                Vec2::new(segment_width, HEIGHT),
            ),
            egui::CornerRadius::same(1),
            if index < active_segments {
                if index >= 25 {
                    Color32::from_rgb(226, 76, 80)
                } else if index >= 19 {
                    Color32::from_rgb(236, 181, 74)
                } else {
                    Color32::from_rgb(73, 190, 132)
                }
            } else {
                Color32::from_rgb(55, 66, 78)
            },
        );
    }
}

fn draw_audio_scale(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    for (label, x, align) in [
        ("-60", rect.left(), Align2::LEFT_CENTER),
        (
            "-40",
            rect.left() + rect.width() / 3.0,
            Align2::CENTER_CENTER,
        ),
        (
            "-20",
            rect.left() + rect.width() * 2.0 / 3.0,
            Align2::CENTER_CENTER,
        ),
        ("0 dB", rect.right(), Align2::RIGHT_CENTER),
    ] {
        ui.painter().text(
            Pos2::new(x, rect.center().y),
            align,
            label,
            FontId::proportional(11.0),
            MUTED,
        );
    }
}

fn draw_audio_icon(painter: &egui::Painter, rect: Rect, icon: AudioChannelIcon, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let center = rect.center();
    match icon {
        AudioChannelIcon::Microphone => {
            painter.rect_stroke(
                Rect::from_min_max(
                    Pos2::new(center.x - 3.0, rect.top() + 1.0),
                    Pos2::new(center.x + 3.0, rect.top() + 11.0),
                ),
                egui::CornerRadius::same(3),
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(rect.left() + 3.0, rect.top() + 8.0),
                    Pos2::new(rect.left() + 3.0, rect.top() + 10.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(rect.right() - 3.0, rect.top() + 8.0),
                    Pos2::new(rect.right() - 3.0, rect.top() + 10.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(rect.left() + 3.0, rect.top() + 10.0),
                    Pos2::new(rect.right() - 3.0, rect.top() + 10.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x, rect.top() + 11.0),
                    Pos2::new(center.x, rect.bottom() - 1.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 4.0, rect.bottom() - 1.0),
                    Pos2::new(center.x + 4.0, rect.bottom() - 1.0),
                ],
                stroke,
            );
        }
        AudioChannelIcon::Speaker => {
            let x = rect.left();
            let y = rect.top();
            painter.line_segment(
                [Pos2::new(x + 2.0, y + 6.0), Pos2::new(x + 6.0, y + 6.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 6.0, y + 6.0), Pos2::new(x + 11.0, y + 2.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 11.0, y + 2.0), Pos2::new(x + 11.0, y + 16.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 11.0, y + 16.0), Pos2::new(x + 6.0, y + 12.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 6.0, y + 12.0), Pos2::new(x + 2.0, y + 12.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 2.0, y + 12.0), Pos2::new(x + 2.0, y + 6.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 14.0, y + 6.0), Pos2::new(x + 16.0, y + 9.0)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(x + 16.0, y + 9.0), Pos2::new(x + 14.0, y + 12.0)],
                stroke,
            );
        }
    }
}

fn danger_small_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let response = ui.add_sized(
        [64.0, 32.0],
        egui::Button::new(RichText::new(label).size(12.0).color(Color32::WHITE))
            .fill(Color32::from_rgb(155, 48, 53))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(190, 66, 72)))
            .corner_radius(egui::CornerRadius::same(6)),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn record_button(ui: &mut egui::Ui, label: &str, state: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), semibold_font(15.0), Color32::WHITE)
        .size()
        .x;
    let width = text_width + 64.0; // dot + gaps + CSS horizontal padding
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), sense);
    let hovered = response.hovered() && enabled;
    let fill = if enabled && hovered {
        Color32::from_rgb(231, 62, 68)
    } else if enabled {
        REC
    } else {
        REC.gamma_multiply(0.45)
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(24), fill);
    let dot_center = Pos2::new(rect.left() + 24.0, rect.center().y);
    if state == "rec" {
        ui.painter().rect_filled(
            Rect::from_center_size(dot_center, Vec2::splat(13.0)),
            egui::CornerRadius::same(3),
            Color32::WHITE,
        );
    } else {
        ui.painter().circle_filled(dot_center, 8.0, Color32::WHITE);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        semibold_font(15.0),
        Color32::WHITE,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn compact_window_label(value: &str, max_chars: usize) -> String {
    let total = value.chars().count();
    if total <= max_chars {
        return value.to_owned();
    }
    if max_chars <= 1 {
        return "…".to_owned();
    }
    let keep = max_chars - 1;
    format!("{}…", value.chars().take(keep).collect::<String>())
}

fn full_width_small_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let width = ui.available_width().max(0.0);
    let response = ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(12.0, 0.0);
        ui.add_sized(
            Vec2::new(width, 32.0),
            egui::Button::new(RichText::new(label).size(14.0).color(TEXT))
                .fill(SURFACE)
                .stroke(Stroke::new(1.0_f32, LINE))
                .corner_radius(egui::CornerRadius::same(6)),
        )
    }).inner;
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn small_button(ui: &mut egui::Ui, label: &str, primary: bool) -> egui::Response {
    let fill = if primary { ACCENT } else { SURFACE };
    let color = if primary { ACCENT_INK } else { TEXT };
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = Vec2::new(12.0, 0.0);
            ui.add(
                egui::Button::new(RichText::new(label).size(14.0).color(color))
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, if primary { ACCENT } else { LINE }))
                    .corner_radius(egui::CornerRadius::same(6))
                    .min_size(Vec2::new(0.0, 32.0)),
            )
        })
        .inner;
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn folder_button(ui: &mut egui::Ui, width: f32, height: f32, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fill = if response.hovered() {
        SURFACE2
    } else {
        SURFACE
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    let icon = Rect::from_min_size(
        rect.left_top() + Vec2::new(14.0, 13.0),
        Vec2::new(16.0, 14.0),
    );
    let stroke = Stroke::new(1.35_f32, TEXT);
    let points = vec![
        Pos2::new(icon.left(), icon.top() + 3.0),
        Pos2::new(icon.left(), icon.top() + 1.5),
        Pos2::new(icon.left() + 4.0, icon.top() + 1.5),
        Pos2::new(icon.left() + 6.0, icon.top() + 3.5),
        Pos2::new(icon.right() - 1.0, icon.top() + 3.5),
        Pos2::new(icon.right(), icon.top() + 5.5),
        Pos2::new(icon.right(), icon.bottom() - 1.0),
        Pos2::new(icon.left() + 1.0, icon.bottom() - 1.0),
        Pos2::new(icon.left(), icon.top() + 3.0),
    ];
    ui.painter().add(Shape::line(points, stroke));
    ui.painter().text(
        Pos2::new(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        TEXT,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn secondary_button(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let response = ui.add_sized(
        [width, height],
        egui::Button::new(RichText::new(label).size(14.0).color(TEXT))
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(egui::CornerRadius::same(6)),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn settings_card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    // Explicitly fill the grid cell so adjacent cards share the same left and
    // right edges instead of shrinking to the intrinsic width of their content.
    let outer_width = ui.available_width().max(0.0);
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |card| {
            // 28 px of inner margin plus the 1 px stroke on each side.
            card.set_min_width((outer_width - 30.0).max(0.0));
            content(card);
        });
    ui.add_space(12.0);
}

/// Like `settings_card`, but pads the card so it ends up exactly as tall as its
/// sibling card. Each card stores its natural content height under `own_key`
/// and pads itself up to the taller of the two values from the previous frame.
fn settings_card_matched(
    ui: &mut egui::Ui,
    own_key: &'static str,
    other_key: &'static str,
    content: impl FnOnce(&mut egui::Ui),
) {
    let ctx = ui.ctx().clone();
    let own_id = egui::Id::new(("settings-card-natural-height", own_key));
    let other_id = egui::Id::new(("settings-card-natural-height", other_key));
    let other: f32 = ctx.data(|d| d.get_temp(other_id)).unwrap_or(0.0);
    let previous_own: f32 = ctx.data(|d| d.get_temp(own_id)).unwrap_or(0.0);
    let outer_width = ui.available_width().max(0.0);
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |card| {
            card.set_min_width((outer_width - 30.0).max(0.0));
            let top = card.min_rect().top();
            content(card);
            let natural = (card.min_rect().bottom() - top).max(0.0);
            card.expand_to_include_y(top + natural.max(other));
            if (natural - previous_own).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(own_id, natural));
                ctx.request_repaint();
            }
        });
    ui.add_space(12.0);
}

fn setting_row_with_tooltip(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    add_control: impl FnOnce(&mut egui::Ui),
) {
    let row_width = ui.available_width();
    let stacked = row_width < 400.0;
    let slot_id = ui.id().with(("setting-slot", label));
    let mut add_control = Some(add_control);

    // Every control must end on the same right edge. Some widgets (padded
    // buttons, text fields) end up wider than the width they were given, so
    // measure the overflow and shrink the slot on the next frame.
    let mut place_control = |ui: &mut egui::Ui, slot_width: f32| {
        let key_width = slot_width.round() as i32;
        let shrink = ui
            .ctx()
            .data(|data| data.get_temp::<(i32, f32)>(slot_id))
            .filter(|(width, _)| *width == key_width)
            .map(|(_, shrink)| shrink)
            .unwrap_or(0.0);
        let slot_right = ui.next_widget_position().x + slot_width;
        let used = ui
            .allocate_ui_with_layout(
                Vec2::new((slot_width - shrink).max(40.0), 34.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.scope(|ui| {
                        ui.spacing_mut().interact_size.y = 34.0;
                        add_control.take().expect("setting control is added once")(ui);
                    })
                    .response
                    .rect
                },
            )
            .inner;
        let overflow = used.right() - slot_right;
        if overflow > 0.5 {
            ui.ctx().data_mut(|data| data.insert_temp(slot_id, (key_width, shrink + overflow)));
            ui.ctx().request_repaint();
        }
    };

    if stacked {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(RichText::new(label).size(13.0).color(MUTED))
                .on_hover_text(tooltip);
            place_control(ui, row_width);
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.add_sized(
                [150.0, 34.0],
                egui::Label::new(RichText::new(label).size(13.0).color(MUTED))
                    .halign(Align::Max),
            )
            .on_hover_text(tooltip);
            let control_width = ui.available_width();
            place_control(ui, control_width);
        });
    }
    ui.add_space(10.0);
}

fn settings_preset_id(settings: &RecorderSettings) -> &'static str {
    let encoder = settings.encoder.as_str();
    let rate = settings.rate_control.as_str();
    match (encoder, settings.output_resolution.as_str(), settings.fps, settings.bitrate_mbps, settings.audio_bitrate_kbps, rate) {
        ("auto_gpu", "1080p", 30, 5, 96, "vbr") => "efficient",
        ("auto_gpu", "1080p", 60, 12, 160, "vbr") => "balanced",
        ("auto_gpu", "1080p", 60, 18, 192, "cbr") => "high",
        ("hevc_mf", "1080p", 30, 4, 96, "vbr") => "compact",
        _ => "custom",
    }
}

fn settings_preset_label(id: &str) -> &'static str {
    match id {
        "efficient" => "Kualitas Efisien",
        "balanced" => "Kualitas Seimbang",
        "high" => "Kualitas Tinggi",
        "compact" => "Ukuran Kecil",
        _ => "Kustom",
    }
}

fn settings_group_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(13.0).strong().color(MUTED));
    ui.add_space(8.0); // h2 padding-bottom from the HTML reference
    let y = ui.cursor().top();
    ui.painter().line_segment(
        [
            Pos2::new(ui.min_rect().left(), y),
            Pos2::new(ui.min_rect().right(), y),
        ],
        Stroke::new(1.0_f32, LINE),
    );
    ui.add_space(14.0); // h2 margin-bottom
}

fn setting_value(ui: &mut egui::Ui, value: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), SURFACE);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.left_center() + Vec2::new(10.0, 0.0),
        Align2::LEFT_CENTER,
        value,
        FontId::proportional(13.0),
        TEXT,
    );
}

fn notice(ui: &mut egui::Ui, message: &str, color: Color32) {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(RichText::new(message).size(12.0).color(color));
        });
}

fn configure_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = SURFACE;
    style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.window_corner_radius = egui::CornerRadius::same(8);
    style.visuals.menu_corner_radius = egui::CornerRadius::same(6);
    style.visuals.extreme_bg_color = SURFACE;
    style.visuals.faint_bg_color = SURFACE2;
    style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.30);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style.visuals.button_frame = true;

    let widgets = &mut style.visuals.widgets;
    widgets.noninteractive.bg_fill = SURFACE;
    widgets.noninteractive.weak_bg_fill = SURFACE;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    widgets.inactive.bg_fill = SURFACE;
    widgets.inactive.weak_bg_fill = SURFACE;
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    widgets.inactive.corner_radius = egui::CornerRadius::same(6);
    widgets.hovered.bg_fill = SURFACE2;
    widgets.hovered.weak_bg_fill = SURFACE2;
    widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    widgets.active.bg_fill = ACCENT.gamma_multiply(0.35);
    widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.35);
    widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    widgets.active.corner_radius = egui::CornerRadius::same(6);
    widgets.open.bg_fill = SURFACE2;
    widgets.open.weak_bg_fill = SURFACE2;
    widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    widgets.open.corner_radius = egui::CornerRadius::same(6);

    // Static labels use the normal pointer; text fields retain their text cursor.
    style.interaction.selectable_labels = false;
    style.interaction.multi_widget_text_select = false;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.interact_size = Vec2::new(34.0, 30.0);
    style.spacing.combo_width = 180.0;
    style.spacing.combo_height = 260.0;
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.slider_width = 170.0;
    style.spacing.slider_rail_height = 6.0;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(15.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.0));

    // Register explicit Windows fonts and make every UI family point to data that
    // was actually loaded. This avoids the previous missing "Ubuntu-Medium" panic.
    let mut fonts = egui::FontDefinitions::default();
    let regular_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
        r"C:\Windows\Fonts\SegUIVar.ttf",
    ];
    let mut regular_font: Option<String> = None;
    for path in regular_candidates {
        if let Ok(bytes) = fs::read(path) {
            let name = "kaptur-system-ui".to_owned();
            fonts
                .font_data
                .insert(name.clone(), egui::FontData::from_owned(bytes).into());
            regular_font = Some(name);
            break;
        }
    }

    let mut semibold_font_name: Option<String> = None;
    for path in [
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ] {
        if let Ok(bytes) = fs::read(path) {
            let name = "kaptur-system-ui-semibold".to_owned();
            fonts
                .font_data
                .insert(name.clone(), egui::FontData::from_owned(bytes).into());
            semibold_font_name = Some(name);
            break;
        }
    }

    if let Some(regular) = regular_font {
        fonts
            .families
            .insert(egui::FontFamily::Proportional, vec![regular.clone()]);
        let mut strong_family = Vec::new();
        if let Some(semibold) = semibold_font_name {
            strong_family.push(semibold);
        }
        strong_family.push(regular);
        fonts.families.insert(
            egui::FontFamily::Name("KapturSemibold".into()),
            strong_family,
        );
    } else {
        // On a non-standard Windows installation, keep only valid built-in entries.
        let valid_names = fonts.font_data.keys().cloned().collect::<Vec<_>>();
        for family in fonts.families.values_mut() {
            family.retain(|name| valid_names.contains(name));
        }
        if let Some(fallback) = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .filter(|family| !family.is_empty())
        {
            fonts
                .families
                .insert(egui::FontFamily::Name("KapturSemibold".into()), fallback);
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_style(style);
}

/// Folder for settings and caches: `Data` next to the Kaptur .exe, so nothing
/// is scattered in the video folder or AppData. Falls back to AppData when the
/// exe folder is not writable.
fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|parent| parent.join("Data")))
        {
            let probe = dir.join(".write-test");
            if fs::create_dir_all(&dir).is_ok() && fs::write(&probe, b"").is_ok() {
                let _ = fs::remove_file(&probe);
                return dir;
            }
        }
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Kaptur")
    })
    .clone()
}

fn config_path() -> PathBuf {
    let path = data_dir().join("settings.toml");
    // One-time migration of the old AppData settings.
    if !path.exists() {
        if let Some(old) = std::env::var_os("APPDATA")
            .map(|base| PathBuf::from(base).join("Kaptur").join("settings.toml"))
            .filter(|old| old.is_file())
        {
            let _ = fs::copy(old, &path);
        }
    }
    path
}

fn save_settings(settings: &RecorderSettings) -> Result<(), String> {
    let path = config_path();
    let parent = path
        .parent()
        .ok_or_else(|| "Folder pengaturan Kaptur tidak valid.".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Gagal membuat folder pengaturan: {error}"))?;
    let serialized = toml::to_string(settings)
        .map_err(|error| format!("Gagal menyusun pengaturan audio: {error}"))?;
    fs::write(path, serialized)
        .map_err(|error| format!("Gagal menyimpan pengaturan audio: {error}"))
}

fn load_settings() -> RecorderSettings {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(mut settings) = toml::from_str::<RecorderSettings>(&raw) {
            settings.fps = normalize_fps(settings.fps);
            if settings.language != "en" && settings.language != "id" {
                settings.language = "en".into();
            }
            if settings.language == "en" {
                settings.filename_template = settings.filename_template
                    .replace("{tanggal}", "{date}")
                    .replace("{jam}", "{time}");
            } else {
                settings.filename_template = settings.filename_template
                    .replace("{date}", "{tanggal}")
                    .replace("{time}", "{jam}");
            }
            return settings;
        }
    }
    RecorderSettings::default()
}

fn format_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

fn human_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (MB * 1024.0))
    } else {
        format!("{:.1} MB", bytes as f64 / MB)
    }
}

fn pick_output_directory(current_dir: &Path, dialog_title: &str) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        let mut dialog = rfd::FileDialog::new().set_title(dialog_title);
        if current_dir.is_dir() {
            dialog = dialog.set_directory(current_dir);
        }
        Ok(dialog.pick_folder())
    }
    #[cfg(not(windows))]
    {
        let _ = (current_dir, dialog_title);
        Err("Pemilih folder hanya tersedia pada Windows.".into())
    }
}

fn open_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let arg = if path.is_dir() {
            path.to_string_lossy().to_string()
        } else {
            format!("/select,{}", path.to_string_lossy())
        };
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Gagal membuka Explorer: {error}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Gagal membuka pengelola berkas: {error}"))
    }
}

const LIBRARY_THUMBNAIL_WIDTH: u32 = 192;
const LIBRARY_THUMBNAIL_HEIGHT: u32 = 108;

fn start_thumbnail_worker() -> (Sender<PathBuf>, Receiver<(PathBuf, Option<Vec<u8>>)>) {
    let (job_tx, job_rx) = std::sync::mpsc::channel::<PathBuf>();
    let (result_tx, result_rx) = std::sync::mpsc::channel::<(PathBuf, Option<Vec<u8>>)>() ;
    let _ = std::thread::Builder::new()
        .name("kaptur-native-thumbnails".into())
        .spawn(move || {
            while let Ok(path) = job_rx.recv() {
                let pixels = load_or_create_library_thumbnail(&path).ok();
                if result_tx.send((path, pixels)).is_err() {
                    break;
                }
            }
        });
    (job_tx, result_rx)
}

fn thumbnail_cache_path(video_path: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    use std::time::UNIX_EPOCH;

    let metadata = fs::metadata(video_path).ok()?;
    let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    video_path.to_string_lossy().to_lowercase().hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    modified.as_secs().hash(&mut hasher);
    modified.subsec_nanos().hash(&mut hasher);

    Some(
        data_dir()
            .join("Cache")
            .join("Thumbnails")
            .join(format!("{:016x}.png", hasher.finish())),
    )
}

fn load_or_create_library_thumbnail(video_path: &Path) -> Result<Vec<u8>, String> {
    let cache_path = thumbnail_cache_path(video_path);
    if let Some(path) = cache_path.as_ref() {
        if path.is_file() {
            if let Ok(cached) = image::open(path) {
                return Ok(cached
                    .resize_exact(
                        LIBRARY_THUMBNAIL_WIDTH,
                        LIBRARY_THUMBNAIL_HEIGHT,
                        image::imageops::FilterType::Triangle,
                    )
                    .to_rgb8()
                    .into_raw());
            }
            let _ = fs::remove_file(path);
        }
    }

    let frame = extract_native_video_thumbnail(video_path)?;
    let pixels = fit_thumbnail_rgb(&frame);
    // Cache is an optimization only. A read-only profile or a full cache disk
    // must not prevent the freshly extracted thumbnail from appearing.
    if let Some(cache_path) = cache_path {
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = image::save_buffer(
            &cache_path,
            &pixels,
            LIBRARY_THUMBNAIL_WIDTH,
            LIBRARY_THUMBNAIL_HEIGHT,
            image::ColorType::Rgb8,
        );
    }
    Ok(pixels)
}

fn fit_thumbnail_rgb(source: &image::RgbaImage) -> Vec<u8> {
    let source_width = source.width().max(1) as f64;
    let source_height = source.height().max(1) as f64;
    let scale = (LIBRARY_THUMBNAIL_WIDTH as f64 / source_width)
        .max(LIBRARY_THUMBNAIL_HEIGHT as f64 / source_height);
    let scaled_width = (source_width * scale).ceil().max(LIBRARY_THUMBNAIL_WIDTH as f64) as u32;
    let scaled_height = (source_height * scale).ceil().max(LIBRARY_THUMBNAIL_HEIGHT as f64) as u32;
    let resized = image::imageops::resize(
        source,
        scaled_width,
        scaled_height,
        image::imageops::FilterType::Lanczos3,
    );
    let left = (scaled_width - LIBRARY_THUMBNAIL_WIDTH) / 2;
    let top = (scaled_height - LIBRARY_THUMBNAIL_HEIGHT) / 2;
    let cropped = image::imageops::crop_imm(
        &resized,
        left,
        top,
        LIBRARY_THUMBNAIL_WIDTH,
        LIBRARY_THUMBNAIL_HEIGHT,
    )
    .to_image();

    // `to_rgb8()` belongs to DynamicImage, not ImageBuffer<Rgba<u8>, _>.
    // Convert the cropped RGBA pixels directly to RGB to avoid that API mismatch.
    let mut rgb = Vec::with_capacity(
        (LIBRARY_THUMBNAIL_WIDTH * LIBRARY_THUMBNAIL_HEIGHT * 3) as usize,
    );
    for pixel in cropped.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
    }
    rgb
}

#[cfg(windows)]
fn extract_native_video_thumbnail(video_path: &Path) -> Result<image::RgbaImage, String> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, IBindCtx,
    };
    use windows::Win32::UI::Shell::{
        SHCreateItemFromParsingName, IShellItemImageFactory, SIIGBF_RESIZETOFIT,
        SIIGBF_THUMBNAILONLY,
    };

    struct ComApartment;
    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct BitmapGuard(HBITMAP);
    impl Drop for BitmapGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }

    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if init.0 < 0 {
        return Err(format!("Inisialisasi COM untuk thumbnail gagal: 0x{:08X}", init.0 as u32));
    }
    let _com = ComApartment;

    let wide_path = video_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<u16>>();
    let factory: IShellItemImageFactory = unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(wide_path.as_ptr()),
            None::<&IBindCtx>,
        )
    }
    .map_err(|error| format!("Windows Shell tidak dapat membuka video untuk thumbnail: {error}"))?;

    // THUMBNAILONLY prevents Windows from returning a generic file icon when
    // no video thumbnail provider is available for the codec/container.
    let bitmap = unsafe {
        factory.GetImage(
            SIZE {
                cx: LIBRARY_THUMBNAIL_WIDTH as i32,
                cy: LIBRARY_THUMBNAIL_HEIGHT as i32,
            },
            SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT,
        )
    }
    .map_err(|error| format!("Windows tidak dapat mengekstrak frame video: {error}"))?;
    let _bitmap = BitmapGuard(bitmap);

    let mut dimensions = BITMAP::default();
    let object_size = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<BITMAP>() as i32,
            Some((&mut dimensions as *mut BITMAP).cast::<c_void>()),
        )
    };
    if object_size == 0 || dimensions.bmWidth <= 0 || dimensions.bmHeight <= 0 {
        return Err("Windows mengembalikan bitmap thumbnail dengan ukuran tidak valid.".into());
    }

    let width = dimensions.bmWidth as u32;
    let height = dimensions.bmHeight as u32;
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Ukuran bitmap thumbnail terlalu besar.".to_string())?;
    let mut bgra = vec![0_u8; byte_len];
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down rows
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0, // BI_RGB
        biSizeImage: byte_len.min(u32::MAX as usize) as u32,
        ..Default::default()
    };

    let dc = unsafe { GetDC(None) };
    if dc.0.is_null() {
        return Err("Tidak dapat membuat device context untuk thumbnail.".into());
    }
    let copied = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    unsafe { ReleaseDC(None, dc) };
    if copied != height as i32 {
        return Err("Windows gagal membaca seluruh pixel thumbnail.".into());
    }

    let mut rgba = Vec::with_capacity(byte_len);
    for pixel in bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    image::RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "Buffer pixel thumbnail tidak valid.".into())
}

#[cfg(not(windows))]
fn extract_native_video_thumbnail(_video_path: &Path) -> Result<image::RgbaImage, String> {
    Err("Ekstraksi thumbnail video native hanya tersedia pada Windows.".into())
}

fn start_duration_worker() -> (
    Sender<PathBuf>,
    Receiver<(PathBuf, Result<Duration, String>)>,
) {
    let (job_tx, job_rx) = std::sync::mpsc::channel::<PathBuf>();
    let (result_tx, result_rx) = std::sync::mpsc::channel::<(PathBuf, Result<Duration, String>)>();
    let _ = std::thread::Builder::new()
        .name("kaptur-recording-durations".into())
        .spawn(move || {
            while let Ok(path) = job_rx.recv() {
                let result = read_recording_duration(&path);
                if result_tx.send((path, result)).is_err() {
                    break;
                }
            }
        });
    (job_tx, result_rx)
}

fn read_recording_duration(path: &Path) -> Result<Duration, String> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path)
        .map_err(|error| format!("Tidak dapat membuka file video: {error}"))?;
    let file_len = file.metadata().map_err(|error| error.to_string())?.len();

    fn read_u32_be(file: &mut fs::File) -> Result<u32, String> {
        let mut bytes = [0_u8; 4];
        file.read_exact(&mut bytes).map_err(|error| error.to_string())?;
        Ok(u32::from_be_bytes(bytes))
    }

    let mut position = 0_u64;
    while position.saturating_add(8) <= file_len {
        file.seek(SeekFrom::Start(position)).map_err(|error| error.to_string())?;
        let size32 = read_u32_be(&mut file)? as u64;
        let mut kind = [0_u8; 4];
        file.read_exact(&mut kind).map_err(|error| error.to_string())?;
        let (box_size, header_size) = if size32 == 1 {
            let extended = ((read_u32_be(&mut file)? as u64) << 32) | read_u32_be(&mut file)? as u64;
            (extended, 16_u64)
        } else if size32 == 0 {
            (file_len - position, 8_u64)
        } else {
            (size32, 8_u64)
        };
        if box_size < header_size || position.saturating_add(box_size) > file_len {
            return Err("Struktur MP4 tidak valid.".into());
        }
        if &kind == b"moov" {
            let moov_end = position + box_size;
            let mut child = position + header_size;
            while child.saturating_add(8) <= moov_end {
                file.seek(SeekFrom::Start(child)).map_err(|error| error.to_string())?;
                let child_size32 = read_u32_be(&mut file)? as u64;
                let mut child_kind = [0_u8; 4];
                file.read_exact(&mut child_kind).map_err(|error| error.to_string())?;
                let (child_size, child_header) = if child_size32 == 1 {
                    let extended = ((read_u32_be(&mut file)? as u64) << 32) | read_u32_be(&mut file)? as u64;
                    (extended, 16_u64)
                } else if child_size32 == 0 {
                    (moov_end - child, 8_u64)
                } else {
                    (child_size32, 8_u64)
                };
                if child_size < child_header || child.saturating_add(child_size) > moov_end {
                    return Err("Atom MP4 internal tidak valid.".into());
                }
                if &child_kind == b"mvhd" {
                    file.seek(SeekFrom::Start(child + child_header)).map_err(|error| error.to_string())?;
                    let mut header = [0_u8; 32];
                    file.read_exact(&mut header).map_err(|error| error.to_string())?;
                    let version = header[0];
                    let (timescale, duration) = if version == 1 {
                        (u32::from_be_bytes(header[20..24].try_into().unwrap()), u64::from_be_bytes(header[24..32].try_into().unwrap()))
                    } else {
                        (u32::from_be_bytes(header[12..16].try_into().unwrap()), u32::from_be_bytes(header[16..20].try_into().unwrap()) as u64)
                    };
                    if timescale == 0 { return Err("Timescale MP4 tidak valid.".into()); }
                    let scale = timescale as u64;
                    let seconds = duration / scale;
                    let remainder = duration % scale;
                    let nanos = ((remainder as u128) * 1_000_000_000_u128 / scale as u128) as u32;
                    return Ok(Duration::new(seconds, nanos));
                }
                child += child_size;
            }
            return Err("Metadata durasi mvhd tidak ditemukan di MP4.".into());
        }
        position += box_size;
    }
    Err("Durasi native hanya tersedia untuk MP4. Rekaman MKV lama tidak dapat dibaca tanpa demuxer tambahan.".into())
}

fn open_file(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(windows)]
fn set_windows_dpi_awareness() {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: *mut c_void) -> i32;
    }
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 (-4). This makes GDI
    // capture pixels and egui pointer coordinates share physical-pixel units.
    let context = (-4isize) as *mut c_void;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(context);
    }
}

#[cfg(not(windows))]
fn set_windows_dpi_awareness() {}

fn embedded_logo_image() -> image::RgbaImage {
    let logo = image::load_from_memory(include_bytes!("../../../ui/logo.png"))
        .expect("embedded Kaptur logo should be a valid PNG")
        .into_rgba8();
    image::imageops::resize(&logo, 256, 256, image::imageops::FilterType::Lanczos3)
}

#[cfg(windows)]
fn set_windows_app_user_model_id() {
    use std::os::windows::ffi::OsStrExt;
    let app_id: Vec<u16> = std::ffi::OsStr::new("Kaptur.ScreenRecorder")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(app_id.as_ptr());
    }
}

#[cfg(not(windows))]
fn set_windows_app_user_model_id() {}

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    let _instance_guard = match single_instance::acquire() {
        Ok(guard) => guard,
        Err(single_instance::AcquireError::AlreadyRunning) => {
            single_instance::show_message(
                "Kaptur is already running. Use the existing window.",
                false,
            );
            return Ok(());
        }
        Err(single_instance::AcquireError::Windows(error)) => {
            single_instance::show_message(
                &format!("Kaptur could not check another instance (Windows error {error})."),
                true,
            );
            return Ok(());
        }
    };

    set_windows_dpi_awareness();
    set_windows_app_user_model_id();
    let logo = embedded_logo_image();
    let icon = egui::IconData {
        rgba: logo.as_raw().clone(),
        width: logo.width(),
        height: logo.height(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kaptur")
            .with_icon(icon)
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([900.0, 640.0])
            .with_resizable(true)
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "Kaptur",
        options,
        Box::new(|cc| Ok(Box::new(KapturApp::new(cc)))),
    )
}
