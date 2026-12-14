use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

static DISPLAYED_COUNTDOWN: AtomicU32 = AtomicU32::new(3);
#[cfg(windows)]
static NEXT_CLASS_ID: AtomicU32 = AtomicU32::new(0);

pub fn countdown_number(elapsed: Duration) -> Option<u8> {
    if elapsed >= Duration::from_secs(2) {
        return None;
    }
    let phase = (elapsed.as_millis() * 3 / 2000).min(2) as u8;
    Some(3 - phase)
}

pub fn start(cancel: Arc<AtomicBool>) -> Result<JoinHandle<()>, String> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(0);
    let worker = thread::Builder::new()
        .name("kaptur-countdown-overlay".into())
        .spawn(move || {
            #[cfg(windows)]
            run_overlay(cancel, ready_tx);
            #[cfg(not(windows))]
            {
                let _ = cancel;
                let _ = ready_tx.send(Ok(()));
            }
        })
        .map_err(|error| format!("Tidak dapat memulai overlay hitung mundur: {error}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(worker),
        Ok(Err(error)) => {
            let _ = worker.join();
            Err(error)
        }
        Err(error) => {
            let _ = worker.join();
            Err(format!("Overlay berhenti saat inisialisasi: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::countdown_number;
    use std::time::Duration;

    #[test]
    fn countdown_shows_three_to_one_over_two_seconds() {
        assert_eq!(countdown_number(Duration::ZERO), Some(3));
        assert_eq!(countdown_number(Duration::from_millis(667)), Some(2));
        assert_eq!(countdown_number(Duration::from_millis(1334)), Some(1));
        assert_eq!(countdown_number(Duration::from_secs(2)), None);
    }
}

#[cfg(windows)]
fn run_overlay(cancel: Arc<AtomicBool>, ready: mpsc::SyncSender<Result<(), String>>) {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hicon = *mut c_void;
    type Hcursor = *mut c_void;
    type Hbrush = *mut c_void;
    type Hdc = *mut c_void;
    type Hgdiobj = *mut c_void;
    type Bool = i32;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        wnd_proc: Option<WndProc>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        instance: Hinstance,
        icon: Hicon,
        cursor: Hcursor,
        background: Hbrush,
        menu_name: *const u16,
        class_name: *const u16,
    }

    #[repr(C)]
    struct Message {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        point: Point,
        private: u32,
    }

    #[repr(C)]
    struct PaintStruct {
        hdc: Hdc,
        erase: Bool,
        paint: Rect,
        restore: Bool,
        inc_update: Bool,
        reserved: [u8; 32],
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hwnd,
            instance: Hinstance,
            parameter: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: Hwnd, key: u32, alpha: u8, flags: u32) -> Bool;
        fn ShowWindow(hwnd: Hwnd, command: i32) -> Bool;
        fn UpdateWindow(hwnd: Hwnd) -> Bool;
        fn PeekMessageW(
            message: *mut Message,
            hwnd: Hwnd,
            minimum: u32,
            maximum: u32,
            remove: u32,
        ) -> Bool;
        fn TranslateMessage(message: *const Message) -> Bool;
        fn DispatchMessageW(message: *const Message) -> Lresult;
        fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: Bool) -> Bool;
        fn DestroyWindow(hwnd: Hwnd) -> Bool;
        fn UnregisterClassW(class_name: *const u16, instance: Hinstance) -> Bool;
        fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> Bool;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn DrawTextW(dc: Hdc, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn CreatePen(style: i32, width: i32, color: u32) -> Hgdiobj;
        fn SelectObject(dc: Hdc, object: Hgdiobj) -> Hgdiobj;
        fn RoundRect(
            dc: Hdc,
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            width: i32,
            height: i32,
        ) -> Bool;
        fn DeleteObject(object: Hgdiobj) -> Bool;
        fn SetBkMode(dc: Hdc, mode: i32) -> i32;
        fn SetTextColor(dc: Hdc, color: u32) -> u32;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strikeout: u32,
            charset: u32,
            output_precision: u32,
            clip_precision: u32,
            quality: u32,
            pitch_and_family: u32,
            face: *const u16,
        ) -> Hgdiobj;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> Hinstance;
        fn GetCurrentProcessId() -> u32;
        fn GetLastError() -> u32;
        fn Sleep(milliseconds: u32);
    }

    const CS_HREDRAW: u32 = 0x0002;
    const CS_VREDRAW: u32 = 0x0001;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const LWA_ALPHA: u32 = 0x0000_0002;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const WM_PAINT: u32 = 0x000F;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_NCHITTEST: u32 = 0x0084;
    const PM_REMOVE: u32 = 0x0001;
    const HTTRANSPARENT: Lresult = -1;
    const TRANSPARENT: i32 = 1;
    const FW_BOLD: i32 = 700;
    const DEFAULT_CHARSET: u32 = 1;
    const CLEARTYPE_QUALITY: u32 = 5;
    const DEFAULT_PITCH: u32 = 0;
    const DT_CENTER: u32 = 0x0000_0001;
    const DT_VCENTER: u32 = 0x0000_0004;
    const DT_SINGLELINE: u32 = 0x0000_0020;

    unsafe extern "system" fn window_proc(
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Lresult {
        match message {
            WM_PAINT => {
                let mut paint: PaintStruct = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut rect: Rect = std::mem::zeroed();
                GetClientRect(hwnd, &mut rect);

                let brush = CreateSolidBrush(0x0030_3C49);
                let pen = CreatePen(0, 0, 0x0030_3C49);
                if !brush.is_null() && !pen.is_null() {
                    let old_brush = SelectObject(dc, brush);
                    let old_pen = SelectObject(dc, pen);
                    RoundRect(dc, 0, 0, rect.right, rect.bottom, 36, 36);
                    SelectObject(dc, old_brush);
                    SelectObject(dc, old_pen);
                }

                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, 0x00FF_FFFF);
                let font_face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
                let font = CreateFontW(
                    -96,
                    0,
                    0,
                    0,
                    FW_BOLD,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    0,
                    0,
                    CLEARTYPE_QUALITY,
                    DEFAULT_PITCH,
                    font_face.as_ptr(),
                );
                let old_font = if !font.is_null() {
                    SelectObject(dc, font)
                } else {
                    null_mut()
                };
                let digits: Vec<u16> = DISPLAYED_COUNTDOWN
                    .load(Ordering::Relaxed)
                    .to_string()
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                DrawTextW(
                    dc,
                    digits.as_ptr(),
                    -1,
                    &mut rect,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                if !old_font.is_null() {
                    SelectObject(dc, old_font);
                }
                if !font.is_null() {
                    DeleteObject(font);
                }
                if !brush.is_null() {
                    DeleteObject(brush);
                }
                if !pen.is_null() {
                    DeleteObject(pen);
                }
                EndPaint(hwnd, &paint);
                0
            }
            WM_ERASEBKGND => 1,
            WM_NCHITTEST => HTTRANSPARENT,
            _ => DefWindowProcW(hwnd, message, w_param, l_param),
        }
    }

    fn fail(ready: &mpsc::SyncSender<Result<(), String>>, operation: &str) {
        let error = unsafe { GetLastError() };
        let _ = ready.send(Err(format!(
            "Overlay hitung mundur gagal {operation} (Windows error {error})."
        )));
    }

    let class_name: Vec<u16> = format!(
        "KapturCountdownOverlay_{}_{}",
        unsafe { GetCurrentProcessId() },
        NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed)
    )
    .encode_utf16()
    .chain(Some(0))
    .collect();
    let instance = unsafe { GetModuleHandleW(null()) };
    if instance.is_null() {
        fail(&ready, "mengambil instance aplikasi");
        return;
    }
    let window_class = WndClassW {
        style: CS_HREDRAW | CS_VREDRAW,
        wnd_proc: Some(window_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        instance,
        icon: null_mut(),
        cursor: null_mut(),
        background: null_mut(),
        menu_name: null(),
        class_name: class_name.as_ptr(),
    };
    if unsafe { RegisterClassW(&window_class) } == 0 {
        fail(&ready, "mendaftarkan kelas window");
        return;
    }

    const WIDTH: i32 = 176;
    const HEIGHT: i32 = 176;
    let x = (unsafe { GetSystemMetrics(0) } - WIDTH) / 2;
    let y = (unsafe { GetSystemMetrics(1) } - HEIGHT) / 2;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP,
            x,
            y,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        unsafe {
            UnregisterClassW(class_name.as_ptr(), instance);
        }
        fail(&ready, "membuat window");
        return;
    }
    if unsafe { SetLayeredWindowAttributes(hwnd, 0, 232, LWA_ALPHA) } == 0 {
        unsafe {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), instance);
        }
        fail(&ready, "mengatur transparansi");
        return;
    }

    DISPLAYED_COUNTDOWN.store(3, Ordering::Relaxed);
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        UpdateWindow(hwnd);
    }
    if ready.send(Ok(())).is_err() {
        cancel.store(true, Ordering::Release);
    }

    let started_at = Instant::now();
    let mut message: Message = unsafe { std::mem::zeroed() };
    while !cancel.load(Ordering::Acquire) {
        let elapsed = started_at.elapsed();
        let Some(number) = countdown_number(elapsed) else {
            break;
        };
        DISPLAYED_COUNTDOWN.store(number as u32, Ordering::Relaxed);
        unsafe {
            InvalidateRect(hwnd, null(), 1);
        }
        while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        unsafe {
            Sleep(16);
        }
    }

    unsafe {
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), instance);
    }
}
