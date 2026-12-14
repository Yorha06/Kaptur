use std::ffi::c_void;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTarget {
    pub title: String,
    pub process_name: String,
    pub width: u32,
    pub height: u32,
    pub hwnd: isize,
}

impl WindowTarget {
    pub fn display_name(&self) -> String {
        if self.title.eq_ignore_ascii_case(&self.process_name) {
            self.process_name.clone()
        } else {
            format!("{} · {}", self.process_name, self.title)
        }
    }
}

fn is_kaptur_process_name(process_name: &str) -> bool {
    process_name.eq_ignore_ascii_case("kaptur.exe")
}

fn process_executable_name(image_path: &str) -> &str {
    image_path
        .rsplit(|character| character == '\\' || character == '/')
        .next()
        .unwrap_or(image_path)
}

fn is_ignored_process_name(process_name: &str) -> bool {
    is_kaptur_process_name(process_name) || process_name.eq_ignore_ascii_case("textinputhost.exe")
}

#[cfg(test)]
mod tests {
    use super::{is_ignored_process_name, process_executable_name, WindowTarget};

    #[test]
    fn window_label_identifies_process_and_title() {
        let target = WindowTarget {
            title: "Sniper Elite 4".into(),
            process_name: "SniperElite4_DX12.exe".into(),
            width: 1920,
            height: 1080,
            hwnd: 1,
        };
        assert_eq!(
            target.display_name(),
            "SniperElite4_DX12.exe · Sniper Elite 4"
        );
    }

    #[test]
    fn executable_name_is_read_from_the_process_image_path() {
        assert_eq!(
            process_executable_name(r"C:\Program Files\Kaptur\kaptur.exe"),
            "kaptur.exe"
        );
        assert_eq!(
            process_executable_name(r"C:\Windows\explorer.exe"),
            "explorer.exe"
        );
    }

    #[test]
    fn kaptur_and_windows_input_experience_are_filtered_case_insensitively() {
        assert!(is_ignored_process_name("KAPTUR.EXE"));
        assert!(is_ignored_process_name("TextInputHost.EXE"));
        assert!(!is_ignored_process_name("SniperElite4_DX12.exe"));
    }
}

#[cfg(windows)]
#[derive(Debug)]
pub struct WindowCaptureFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[cfg(windows)]
pub struct WindowCaptureService {
    capture: Option<windows_capture::capture::CaptureControl<WindowFrameHandler, String>>,
    receiver: Option<std::sync::mpsc::Receiver<WindowCaptureFrame>>,
    error: Option<String>,
}

#[cfg(windows)]
impl WindowCaptureService {
    pub fn start(
        target: &WindowTarget,
        draw_cursor: bool,
        minimum_interval: Option<std::time::Duration>,
    ) -> Result<Self, String> {
        use std::sync::mpsc::sync_channel;
        use windows_capture::capture::GraphicsCaptureApiHandler;
        use windows_capture::settings::{
            ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
            MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
        };
        use windows_capture::window::Window;

        let (sender, receiver) = sync_channel(2);
        let window = Window::from_raw_hwnd(target.hwnd as *mut c_void);
        let settings = Settings::new(
            window,
            if draw_cursor {
                CursorCaptureSettings::WithCursor
            } else {
                CursorCaptureSettings::WithoutCursor
            },
            DrawBorderSettings::Default,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            (sender, minimum_interval),
        );
        let capture = WindowFrameHandler::start_free_threaded(settings)
            .map_err(|error| format!("Windows Graphics Capture tidak dapat memulai: {error}"))?;
        Ok(Self {
            capture: Some(capture),
            receiver: Some(receiver),
            error: None,
        })
    }

    pub fn take_receiver(
        &mut self,
    ) -> Result<std::sync::mpsc::Receiver<WindowCaptureFrame>, String> {
        self.receiver
            .take()
            .ok_or_else(|| "Penerima frame jendela sudah digunakan.".to_owned())
    }

    pub fn is_running(&mut self) -> bool {
        if self
            .capture
            .as_ref()
            .map(windows_capture::capture::CaptureControl::is_finished)
            .unwrap_or(false)
        {
            self.collect_finished();
        }
        self.capture.is_some()
    }

    pub fn take_error(&mut self) -> Option<String> {
        if self
            .capture
            .as_ref()
            .map(windows_capture::capture::CaptureControl::is_finished)
            .unwrap_or(false)
        {
            self.collect_finished();
        }
        self.error.take()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let Some(capture) = self.capture.take() else {
            return self.error.take().map_or(Ok(()), Err);
        };
        let result = if capture.is_finished() {
            capture.wait()
        } else {
            capture.stop()
        };
        result
            .map_err(|error| error.to_string())
            .and_then(|()| self.error.take().map_or(Ok(()), Err))
    }

    fn collect_finished(&mut self) {
        if let Some(capture) = self.capture.take() {
            if let Err(error) = capture.wait() {
                self.error = Some(error.to_string());
            }
        }
    }
}

#[cfg(windows)]
impl Drop for WindowCaptureService {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(windows)]
struct WindowFrameHandler {
    sender: std::sync::mpsc::SyncSender<WindowCaptureFrame>,
    minimum_interval: Option<std::time::Duration>,
    last_frame_at: Option<std::time::Instant>,
    scratch: Vec<u8>,
}

#[cfg(windows)]
impl windows_capture::capture::GraphicsCaptureApiHandler for WindowFrameHandler {
    type Flags = (
        std::sync::mpsc::SyncSender<WindowCaptureFrame>,
        Option<std::time::Duration>,
    );
    type Error = String;

    fn new(context: windows_capture::capture::Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            sender: context.flags.0,
            minimum_interval: context.flags.1,
            last_frame_at: None,
            scratch: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut windows_capture::frame::Frame,
        _capture_control: windows_capture::graphics_capture_api::InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let now = std::time::Instant::now();
        if self
            .last_frame_at
            .zip(self.minimum_interval)
            .map(|(last, interval)| now.duration_since(last) < interval)
            .unwrap_or(false)
        {
            return Ok(());
        }

        let width = frame.width();
        let height = frame.height();
        let buffer = frame.buffer().map_err(|error| error.to_string())?;
        let bgra = buffer.as_nopadding_buffer(&mut self.scratch).to_vec();
        let expected_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "Ukuran frame jendela terlalu besar.".to_owned())?
            as usize;
        if bgra.len() != expected_len {
            return Err(format!(
                "Ukuran buffer frame tidak cocok: {} byte, seharusnya {expected_len}.",
                bgra.len()
            ));
        }
        match self.sender.try_send(WindowCaptureFrame {
            width,
            height,
            bgra,
        }) {
            Ok(()) => {
                self.last_frame_at = Some(now);
                Ok(())
            }
            Err(std::sync::mpsc::TrySendError::Full(_)) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                Err("Penerima frame jendela sudah ditutup.".into())
            }
        }
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        Err("Jendela target ditutup saat sedang direkam.".into())
    }
}

#[cfg(windows)]
pub fn enumerate_windows() -> Result<Vec<WindowTarget>, String> {
    let mut windows: Vec<WindowTarget> = Vec::new();
    let success = unsafe {
        EnumWindows(
            Some(collect_window),
            (&mut windows as *mut Vec<WindowTarget>) as isize,
        )
    };
    if success == 0 {
        return Err("Windows gagal membaca daftar jendela.".into());
    }
    windows.sort_by_cached_key(|window| {
        (
            window.process_name.to_lowercase(),
            window.title.to_lowercase(),
        )
    });
    Ok(windows)
}

#[cfg(not(windows))]
pub fn enumerate_windows() -> Result<Vec<WindowTarget>, String> {
    Err("Perekaman jendela hanya tersedia pada Windows.".into())
}

#[cfg(windows)]
type Hwnd = *mut c_void;
#[cfg(windows)]
type Bool = i32;
#[cfg(windows)]
type Lparam = isize;
#[cfg(windows)]
type EnumWindowsCallback = unsafe extern "system" fn(Hwnd, Lparam) -> Bool;

#[cfg(windows)]
#[repr(C)]
struct WindowRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: Option<EnumWindowsCallback>, lparam: Lparam) -> Bool;
    fn IsWindowVisible(hwnd: Hwnd) -> Bool;
    fn IsIconic(hwnd: Hwnd) -> Bool;
    fn GetWindow(hwnd: Hwnd, command: u32) -> Hwnd;
    fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    fn GetWindowTextLengthW(hwnd: Hwnd) -> i32;
    fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, max_count: i32) -> i32;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut WindowRect) -> Bool;
    fn GetWindowThreadProcessId(hwnd: Hwnd, process_id: *mut u32) -> u32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(desired_access: u32, inherit_handle: Bool, process_id: u32) -> Hwnd;
    fn QueryFullProcessImageNameW(
        process: Hwnd,
        flags: u32,
        image_name: *mut u16,
        size: *mut u32,
    ) -> Bool;
    fn CloseHandle(handle: Hwnd) -> Bool;
}

#[cfg(windows)]
unsafe fn process_image_path(process_id: u32) -> Option<String> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
    if process.is_null() {
        return None;
    }

    let mut image_path = vec![0_u16; 32_768];
    let mut size = image_path.len() as u32;
    let succeeded = QueryFullProcessImageNameW(process, 0, image_path.as_mut_ptr(), &mut size);
    let _ = CloseHandle(process);
    if succeeded == 0 || size == 0 {
        return None;
    }
    image_path.truncate(size as usize);
    Some(String::from_utf16_lossy(&image_path))
}

#[cfg(windows)]
unsafe extern "system" fn collect_window(hwnd: Hwnd, lparam: Lparam) -> Bool {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return 1;
    }

    const GW_OWNER: u32 = 4;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x80;
    const WS_EX_APPWINDOW: isize = 0x40000;
    let extended_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if extended_style & WS_EX_TOOLWINDOW != 0
        || (!GetWindow(hwnd, GW_OWNER).is_null() && extended_style & WS_EX_APPWINDOW == 0)
    {
        return 1;
    }

    let current_process = GetCurrentProcessId();
    let mut process_id = 0;
    GetWindowThreadProcessId(hwnd, &mut process_id);
    if process_id == 0 || process_id == current_process {
        return 1;
    }

    let Some(image_path) = process_image_path(process_id) else {
        return 1;
    };
    let process_name = process_executable_name(&image_path);
    if is_ignored_process_name(process_name) {
        return 1;
    }

    let title_length = GetWindowTextLengthW(hwnd);
    let title = if title_length > 0 {
        let mut title_buffer = vec![0_u16; title_length as usize + 1];
        let copied = GetWindowTextW(hwnd, title_buffer.as_mut_ptr(), title_buffer.len() as i32);
        title_buffer.truncate(copied.max(0) as usize);
        String::from_utf16_lossy(&title_buffer).trim().to_owned()
    } else {
        String::new()
    };
    let process_name = process_name.to_owned();
    let title = if title.is_empty() {
        process_name.clone()
    } else {
        title
    };
    if title.is_empty() {
        return 1;
    }

    let mut rect = WindowRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return 1;
    }
    let width = rect.right.saturating_sub(rect.left) as u32;
    let height = rect.bottom.saturating_sub(rect.top) as u32;
    if width < 64 || height < 64 {
        return 1;
    }

    let windows = &mut *(lparam as *mut Vec<WindowTarget>);
    windows.push(WindowTarget {
        title,
        process_name,
        width,
        height,
        hwnd: hwnd as isize,
    });
    1
}

#[cfg(all(test, windows))]
mod integration_tests {
    use super::{enumerate_windows, WindowCaptureService};
    use std::collections::HashSet;
    use std::time::Duration;

    #[test]
    #[ignore = "requires an open, visibly rendered target window"]
    fn wgc_captures_visible_window_content() {
        let target_title = std::env::var("KAPTUR_WGC_TEST_TITLE")
            .expect("set KAPTUR_WGC_TEST_TITLE to the exact target window title");
        let target = enumerate_windows()
            .expect("enumerate target windows")
            .into_iter()
            .find(|window| window.title == target_title)
            .expect("find target window");
        let mut capture =
            WindowCaptureService::start(&target, false, None).expect("start WGC capture");
        let receiver = capture.take_receiver().expect("get frame receiver");
        let frame = receiver
            .recv_timeout(Duration::from_secs(8))
            .expect("receive first WGC frame");

        assert!(frame.width >= 64 && frame.height >= 64);
        assert_eq!(
            frame.bgra.len(),
            frame.width as usize * frame.height as usize * 4
        );
        let colors = (1..=3)
            .flat_map(|row| (1..=3).map(move |column| (row, column)))
            .map(|(row, column)| {
                let x = frame.width * column / 4;
                let y = frame.height * row / 4;
                let offset = ((y * frame.width + x) * 4) as usize;
                [
                    frame.bgra[offset],
                    frame.bgra[offset + 1],
                    frame.bgra[offset + 2],
                ]
            })
            .collect::<HashSet<_>>();
        assert!(
            colors.len() > 1,
            "WGC frame center is blank or uniform; sampled {} unique colors",
            colors.len()
        );
        capture.stop().expect("stop WGC capture");
    }
}

/// Native Windows Graphics Capture service for the primary display.
#[cfg(windows)]
pub struct MonitorCaptureService {
    capture: Option<windows_capture::capture::CaptureControl<MonitorFrameHandler, String>>,
    receiver: Option<std::sync::mpsc::Receiver<WindowCaptureFrame>>,
    error: Option<String>,
}

#[cfg(windows)]
impl MonitorCaptureService {
    pub fn start(
        draw_cursor: bool,
        minimum_interval: Option<std::time::Duration>,
    ) -> Result<Self, String> {
        use std::sync::mpsc::sync_channel;
        use windows_capture::capture::GraphicsCaptureApiHandler;
        use windows_capture::monitor::Monitor;
        use windows_capture::settings::{
            ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
            MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
        };

        let (sender, receiver) = sync_channel(2);
        let monitor = Monitor::primary()
            .map_err(|error| format!("Tidak dapat menemukan monitor utama: {error}"))?;
        let settings = Settings::new(
            monitor,
            if draw_cursor {
                CursorCaptureSettings::WithCursor
            } else {
                CursorCaptureSettings::WithoutCursor
            },
            DrawBorderSettings::WithoutBorder,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            (sender, minimum_interval),
        );
        let capture = MonitorFrameHandler::start_free_threaded(settings)
            .map_err(|error| format!("Windows Graphics Capture tidak dapat memulai: {error}"))?;
        Ok(Self {
            capture: Some(capture),
            receiver: Some(receiver),
            error: None,
        })
    }

    pub fn take_receiver(
        &mut self,
    ) -> Result<std::sync::mpsc::Receiver<WindowCaptureFrame>, String> {
        self.receiver
            .take()
            .ok_or_else(|| "Penerima frame monitor sudah digunakan.".to_owned())
    }

    pub fn is_running(&mut self) -> bool {
        if self.capture.as_ref().map(|capture| capture.is_finished()).unwrap_or(false) {
            self.collect_finished();
        }
        self.capture.is_some()
    }

    pub fn take_error(&mut self) -> Option<String> {
        if self.capture.as_ref().map(|capture| capture.is_finished()).unwrap_or(false) {
            self.collect_finished();
        }
        self.error.take()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let Some(capture) = self.capture.take() else {
            return self.error.take().map_or(Ok(()), Err);
        };
        let result = if capture.is_finished() { capture.wait() } else { capture.stop() };
        result
            .map_err(|error| error.to_string())
            .and_then(|()| self.error.take().map_or(Ok(()), Err))
    }

    fn collect_finished(&mut self) {
        if let Some(capture) = self.capture.take() {
            if let Err(error) = capture.wait() {
                self.error = Some(error.to_string());
            }
        }
    }
}

#[cfg(windows)]
impl Drop for MonitorCaptureService {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(windows)]
struct MonitorFrameHandler {
    sender: std::sync::mpsc::SyncSender<WindowCaptureFrame>,
    minimum_interval: Option<std::time::Duration>,
    last_frame_at: Option<std::time::Instant>,
    scratch: Vec<u8>,
}

#[cfg(windows)]
impl windows_capture::capture::GraphicsCaptureApiHandler for MonitorFrameHandler {
    type Flags = (
        std::sync::mpsc::SyncSender<WindowCaptureFrame>,
        Option<std::time::Duration>,
    );
    type Error = String;

    fn new(context: windows_capture::capture::Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            sender: context.flags.0,
            minimum_interval: context.flags.1,
            last_frame_at: None,
            scratch: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut windows_capture::frame::Frame,
        _capture_control: windows_capture::graphics_capture_api::InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let now = std::time::Instant::now();
        if self
            .last_frame_at
            .zip(self.minimum_interval)
            .map(|(last, interval)| now.duration_since(last) < interval)
            .unwrap_or(false)
        {
            return Ok(());
        }

        let width = frame.width();
        let height = frame.height();
        let buffer = frame.buffer().map_err(|error| error.to_string())?;
        let bgra = buffer.as_nopadding_buffer(&mut self.scratch).to_vec();
        let expected_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "Ukuran frame monitor terlalu besar.".to_owned())? as usize;
        if bgra.len() != expected_len {
            return Err(format!(
                "Ukuran buffer frame monitor tidak cocok: {} byte, seharusnya {expected_len}.",
                bgra.len()
            ));
        }
        match self.sender.try_send(WindowCaptureFrame { width, height, bgra }) {
            Ok(()) => {
                self.last_frame_at = Some(now);
                Ok(())
            }
            Err(std::sync::mpsc::TrySendError::Full(_)) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                Err("Penerima frame monitor sudah ditutup.".into())
            }
        }
    }
}
