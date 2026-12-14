use std::path::Path;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(windows)]
static NEXT_CLASS_ID: AtomicU32 = AtomicU32::new(0);

/// Shows a brief, non-activating desktop notification after a hotkey stop
/// has been finalized by the recorder worker.
pub fn show_saved_toast(path: &Path, english: bool) {
    let filename = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .chars()
        .take(72)
        .collect::<String>();
    let title = if english { "Recording saved" } else { "Rekaman tersimpan" };

    #[cfg(windows)]
    {
        let _ = thread::Builder::new()
            .name("kaptur-saved-toast".into())
            .spawn(move || run_overlay(title.to_owned(), filename));
    }
    #[cfg(not(windows))]
    {
        let _ = (title, filename);
    }
}

#[cfg(windows)]
fn run_overlay(title: String, filename: String) {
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
    struct Point { x: i32, y: i32 }
    #[repr(C)]
    struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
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
        fn CreateWindowExW(ex_style: u32, class_name: *const u16, window_name: *const u16,
            style: u32, x: i32, y: i32, width: i32, height: i32,
            parent: Hwnd, menu: Hwnd, instance: Hinstance, parameter: *mut c_void) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: Hwnd, key: u32, alpha: u8, flags: u32) -> Bool;
        fn ShowWindow(hwnd: Hwnd, command: i32) -> Bool;
        fn UpdateWindow(hwnd: Hwnd) -> Bool;
        fn PeekMessageW(message: *mut Message, hwnd: Hwnd, minimum: u32, maximum: u32, remove: u32) -> Bool;
        fn TranslateMessage(message: *const Message) -> Bool;
        fn DispatchMessageW(message: *const Message) -> Lresult;
        fn DestroyWindow(hwnd: Hwnd) -> Bool;
        fn UnregisterClassW(class_name: *const u16, instance: Hinstance) -> Bool;
        fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> Bool;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, max_count: i32) -> i32;
        fn DrawTextW(dc: Hdc, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn CreatePen(style: i32, width: i32, color: u32) -> Hgdiobj;
        fn SelectObject(dc: Hdc, object: Hgdiobj) -> Hgdiobj;
        fn RoundRect(dc: Hdc, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> Bool;
        fn DeleteObject(object: Hgdiobj) -> Bool;
        fn SetBkMode(dc: Hdc, mode: i32) -> i32;
        fn SetTextColor(dc: Hdc, color: u32) -> u32;
        fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32,
            italic: u32, underline: u32, strikeout: u32, charset: u32, output_precision: u32,
            clip_precision: u32, quality: u32, pitch_and_family: u32, face: *const u16) -> Hgdiobj;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> Hinstance;
        fn GetCurrentProcessId() -> u32;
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
    const FW_NORMAL: i32 = 400;
    const DEFAULT_CHARSET: u32 = 1;
    const CLEARTYPE_QUALITY: u32 = 5;
    const DEFAULT_PITCH: u32 = 0;
    const DT_LEFT: u32 = 0x0000;
    const DT_VCENTER: u32 = 0x0004;
    const DT_SINGLELINE: u32 = 0x0020;
    const DT_END_ELLIPSIS: u32 = 0x8000;

    unsafe extern "system" fn window_proc(hwnd: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> Lresult {
        match message {
            WM_PAINT => {
                let mut paint: PaintStruct = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut client: Rect = std::mem::zeroed();
                GetClientRect(hwnd, &mut client);
                let brush = CreateSolidBrush(0x0030_3C49);
                let pen = CreatePen(0, 0, 0x0030_3C49);
                if !brush.is_null() && !pen.is_null() {
                    let old_brush = SelectObject(dc, brush);
                    let old_pen = SelectObject(dc, pen);
                    RoundRect(dc, 0, 0, client.right, client.bottom, 18, 18);
                    SelectObject(dc, old_brush);
                    SelectObject(dc, old_pen);
                }
                SetBkMode(dc, TRANSPARENT);
                let face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
                let title_font = CreateFontW(-21, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, DEFAULT_PITCH, face.as_ptr());
                let body_font = CreateFontW(-15, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, DEFAULT_PITCH, face.as_ptr());
                let old_font = if !title_font.is_null() { SelectObject(dc, title_font) } else { null_mut() };
                SetTextColor(dc, 0x008A_D99F);
                let title: Vec<u16> = "✓".encode_utf16().chain(Some(0)).collect();
                let mut title_rect = Rect { left: 20, top: 11, right: client.right - 18, bottom: 41 };
                DrawTextW(dc, title.as_ptr(), -1, &mut title_rect, DT_LEFT | DT_SINGLELINE);
                if !body_font.is_null() { SelectObject(dc, body_font); }
                SetTextColor(dc, 0x00FF_FFFF);
                let mut text = vec![0u16; 512];
                GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
                let mut body_rect = Rect { left: 20, top: 40, right: client.right - 18, bottom: client.bottom - 8 };
                DrawTextW(dc, text.as_ptr(), -1, &mut body_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                if !old_font.is_null() { SelectObject(dc, old_font); }
                if !title_font.is_null() { DeleteObject(title_font); }
                if !body_font.is_null() { DeleteObject(body_font); }
                if !brush.is_null() { DeleteObject(brush); }
                if !pen.is_null() { DeleteObject(pen); }
                EndPaint(hwnd, &paint);
                0
            }
            WM_ERASEBKGND => 1,
            WM_NCHITTEST => HTTRANSPARENT,
            _ => DefWindowProcW(hwnd, message, w_param, l_param),
        }
    }

    let class_name: Vec<u16> = format!(
        "KapturSavedToast_{}_{}",
        unsafe { GetCurrentProcessId() },
        NEXT_CLASS_ID.fetch_add(1, Ordering::Relaxed)
    ).encode_utf16().chain(Some(0)).collect();
    let instance = unsafe { GetModuleHandleW(null()) };
    if instance.is_null() { return; }
    let class = WndClassW {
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
    if unsafe { RegisterClassW(&class) } == 0 { return; }

    const WIDTH: i32 = 360;
    const HEIGHT: i32 = 68;
    let x = (unsafe { GetSystemMetrics(0) } - WIDTH) / 2;
    let y = 28;
    let display_text = format!("{title}  ·  {filename}");
    let title_w: Vec<u16> = display_text.encode_utf16().chain(Some(0)).collect();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            class_name.as_ptr(), title_w.as_ptr(), WS_POPUP,
            x, y, WIDTH, HEIGHT, null_mut(), null_mut(), instance, null_mut(),
        )
    };
    if hwnd.is_null() {
        unsafe { UnregisterClassW(class_name.as_ptr(), instance); }
        return;
    }
    if unsafe { SetLayeredWindowAttributes(hwnd, 0, 238, LWA_ALPHA) } == 0 {
        unsafe { DestroyWindow(hwnd); UnregisterClassW(class_name.as_ptr(), instance); }
        return;
    }
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); UpdateWindow(hwnd); }
    let started = Instant::now();
    let mut message: Message = unsafe { std::mem::zeroed() };
    while started.elapsed() < Duration::from_millis(2300) {
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            Sleep(16);
        }
    }
    unsafe { DestroyWindow(hwnd); UnregisterClassW(class_name.as_ptr(), instance); }
}
