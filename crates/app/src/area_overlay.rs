//! Native Windows desktop region picker.
//!
//! The selector is a transparent, topmost Win32 popup covering the real
//! primary desktop. It does not use the Kaptur preview texture or coordinates
//! from the Kaptur window. Per-pixel alpha keeps the entire desktop surface
//! hit-testable while leaving unpainted pixels effectively transparent.

use crate::recorder::CaptureRegion;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub fn begin_selection(
    screen_width: u32,
    screen_height: u32,
    english: bool,
) -> Receiver<Result<Option<CaptureRegion>, String>> {
    let (tx, rx) = mpsc::channel();
    let worker_tx = tx.clone();
    let spawn = thread::Builder::new()
        .name("kaptur-native-area-selector".into())
        .spawn(move || {
            #[cfg(windows)]
            {
                win32::run(screen_width, screen_height, english, worker_tx);
            }
            #[cfg(not(windows))]
            {
                let message = if english {
                    "Native desktop region selection is only available on Windows."
                } else {
                    "Pemilihan area desktop native hanya tersedia di Windows."
                };
                let _ = worker_tx.send(Err(message.into()));
            }
        });
    if let Err(error) = spawn {
        let message = if english {
            format!("Could not start the desktop region selector: {error}")
        } else {
            format!("Tidak dapat menjalankan pemilih area desktop: {error}")
        };
        let _ = tx.send(Err(message));
    }
    rx
}

/// Convert the two physical desktop pointer positions into an even-sized
/// gdigrab crop. Coordinates are in primary-desktop pixels, not preview pixels.
pub fn normalize_desktop_region(
    start_x: i32,
    start_y: i32,
    end_x: i32,
    end_y: i32,
    screen_width: u32,
    screen_height: u32,
) -> Result<CaptureRegion, String> {
    if screen_width < 64 || screen_height < 64 {
        return Err("Resolusi monitor utama tidak valid untuk pemilihan area.".into());
    }
    let x0 = start_x.min(end_x).max(0) as u32;
    let y0 = start_y.min(end_y).max(0) as u32;
    let x1 = start_x.max(end_x).max(0).min(screen_width as i32) as u32;
    let y1 = start_y.max(end_y).max(0).min(screen_height as i32) as u32;
    let x = x0.min(screen_width.saturating_sub(2));
    let y = y0.min(screen_height.saturating_sub(2));
    let width = x1.saturating_sub(x).min(screen_width.saturating_sub(x)) & !1;
    let height = y1.saturating_sub(y).min(screen_height.saturating_sub(y)) & !1;
    if width < 64 || height < 64 {
        return Err("Area terlalu kecil. Pilih minimal 64 × 64 piksel di desktop.".into());
    }
    Ok(CaptureRegion {
        x,
        y,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::normalize_desktop_region;
    use crate::recorder::CaptureRegion;

    #[test]
    fn desktop_drag_returns_physical_desktop_pixels() {
        let area = normalize_desktop_region(240, 120, 1200, 660, 1920, 1080).unwrap();
        assert_eq!(
            area,
            CaptureRegion {
                x: 240,
                y: 120,
                width: 960,
                height: 540
            }
        );
    }

    #[test]
    fn reverse_drag_is_normalized() {
        let area = normalize_desktop_region(1200, 660, 240, 120, 1920, 1080).unwrap();
        assert_eq!(
            area,
            CaptureRegion {
                x: 240,
                y: 120,
                width: 960,
                height: 540
            }
        );
    }

    #[test]
    fn small_desktop_selection_is_rejected() {
        assert!(normalize_desktop_region(20, 20, 50, 50, 1920, 1080).is_err());
    }

    #[test]
    fn selections_starting_at_each_desktop_corner_are_valid() {
        let cases = [
            ((0, 0), (80, 80), (0, 0)),
            ((1840, 0), (1920, 80), (1840, 0)),
            ((0, 1000), (80, 1080), (0, 1000)),
            ((1840, 1000), (1920, 1080), (1840, 1000)),
        ];

        for ((start_x, start_y), (end_x, end_y), (expected_x, expected_y)) in cases {
            let region =
                normalize_desktop_region(start_x, start_y, end_x, end_y, 1920, 1080).unwrap();
            assert_eq!((region.x, region.y), (expected_x, expected_y));
            assert_eq!((region.width, region.height), (80, 80));
        }
    }

    #[test]
    fn center_and_smallest_allowed_selections_preserve_physical_coordinates() {
        let center = normalize_desktop_region(920, 500, 1000, 580, 1920, 1080).unwrap();
        assert_eq!(
            center,
            CaptureRegion {
                x: 920,
                y: 500,
                width: 80,
                height: 80,
            }
        );

        let smallest = normalize_desktop_region(100, 100, 164, 164, 1920, 1080).unwrap();
        assert_eq!((smallest.width, smallest.height), (64, 64));
    }
}

#[cfg(windows)]
mod win32 {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::mem::zeroed;
    use std::ptr::{null, null_mut};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hicon = *mut c_void;
    type Hcursor = *mut c_void;
    type Hbrush = *mut c_void;
    type Hdc = *mut c_void;
    type Hgdiobj = *mut c_void;
    type Hbitmap = *mut c_void;
    type Hmenu = *mut c_void;
    type Lresult = isize;
    type Wparam = usize;
    type Lparam = isize;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult;

    const CS_HREDRAW: u32 = 0x0002;
    const CS_VREDRAW: u32 = 0x0001;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const SW_SHOWMAXIMIZED: i32 = 3;
    const WM_DESTROY: u32 = 0x0002;
    const WM_PAINT: u32 = 0x000F;
    const WM_CLOSE: u32 = 0x0010;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_SETCURSOR: u32 = 0x0020;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_NCHITTEST: u32 = 0x0084;
    const VK_ESCAPE: usize = 0x1B;
    const IDC_CROSS: usize = 32515;
    const HTCLIENT: isize = 1;
    const PS_SOLID: i32 = 0;
    const NULL_BRUSH: i32 = 5;
    const TRANSPARENT: i32 = 1;
    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const AC_SRC_OVER: u8 = 0;
    const AC_SRC_ALPHA: u8 = 1;
    const ULW_ALPHA: u32 = 2;
    const DT_CENTER: u32 = 0x0000_0001;
    const DT_VCENTER: u32 = 0x0000_0004;
    const DT_SINGLELINE: u32 = 0x0000_0020;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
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
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct PaintStruct {
        hdc: Hdc,
        erase: i32,
        paint: Rect,
        restore: i32,
        inc_update: i32,
        reserved: [u8; 32],
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels_per_meter: i32,
        y_pels_per_meter: i32,
        colors_used: u32,
        colors_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [u32; 1],
    }

    #[repr(C)]
    struct BlendFunction {
        operation: u8,
        flags: u8,
        source_constant_alpha: u8,
        alpha_format: u8,
    }

    #[repr(C)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn DefWindowProcW(hwnd: Hwnd, message: u32, w: Wparam, l: Lparam) -> Lresult;
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hmenu,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
        fn UpdateWindow(hwnd: Hwnd) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn SetFocus(hwnd: Hwnd) -> Hwnd;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn IsZoomed(hwnd: Hwnd) -> i32;
        fn DrawTextW(dc: Hdc, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
        fn BeginPaint(hwnd: Hwnd, paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, paint: *const PaintStruct) -> i32;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: i32) -> i32;
        fn CreateCompatibleDC(dc: Hdc) -> Hdc;
        fn DeleteDC(dc: Hdc) -> i32;
        fn CreateDIBSection(
            dc: Hdc,
            info: *const BitmapInfo,
            usage: u32,
            bits: *mut *mut c_void,
            section: *mut c_void,
            offset: u32,
        ) -> Hbitmap;
        fn UpdateLayeredWindow(
            hwnd: Hwnd,
            destination_dc: Hdc,
            destination: *const Point,
            size: *const Size,
            source_dc: Hdc,
            source: *const Point,
            color_key: u32,
            blend: *const BlendFunction,
            flags: u32,
        ) -> i32;
        fn SetCapture(hwnd: Hwnd) -> Hwnd;
        fn ReleaseCapture() -> i32;
        fn SetCursor(cursor: Hcursor) -> Hcursor;
        fn LoadCursorW(instance: Hinstance, name: *const u16) -> Hcursor;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn PostQuitMessage(code: i32);
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn FillRect(dc: Hdc, rect: *const Rect, brush: Hbrush) -> i32;
        fn CreatePen(style: i32, width: i32, color: u32) -> Hgdiobj;
        fn GetStockObject(object: i32) -> Hgdiobj;
        fn SelectObject(dc: Hdc, object: Hgdiobj) -> Hgdiobj;
        fn Rectangle(dc: Hdc, left: i32, top: i32, right: i32, bottom: i32) -> i32;
        fn DeleteObject(object: Hgdiobj) -> i32;
        fn SetBkMode(dc: Hdc, mode: i32) -> i32;
        fn SetTextColor(dc: Hdc, color: u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
    }

    struct SelectorState {
        tx: Sender<Result<Option<CaptureRegion>, String>>,
        start: Option<Point>,
        current: Point,
        screen_width: u32,
        screen_height: u32,
        english: bool,
        completed: bool,
    }

    thread_local! {
        static STATE: RefCell<Option<SelectorState>> = const { RefCell::new(None) };
    }

    fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn signed_low(value: isize) -> i32 {
        (value as u16 as i16) as i32
    }
    fn signed_high(value: isize) -> i32 {
        ((value >> 16) as u16 as i16) as i32
    }

    unsafe fn paint_layered_overlay(hwnd: Hwnd, paint: &PaintStruct) -> Result<(), &'static str> {
        let mut client: Rect = zeroed();
        if GetClientRect(hwnd, &mut client) == 0 || client.right <= 0 || client.bottom <= 0 {
            return Err("Tidak dapat membaca ukuran overlay pemilihan area.");
        }
        let byte_count = (client.right as usize)
            .checked_mul(client.bottom as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or("Ukuran gambar overlay pemilihan area terlalu besar.")?;

        let memory_dc = CreateCompatibleDC(paint.hdc);
        if memory_dc.is_null() {
            return Err("Tidak dapat membuat surface overlay pemilihan area.");
        }

        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                width: client.right,
                height: -client.bottom,
                planes: 1,
                bit_count: 32,
                compression: BI_RGB,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [0],
        };
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(paint.hdc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if bitmap.is_null() || pixels.is_null() {
            DeleteDC(memory_dc);
            return Err("Tidak dapat mengalokasikan gambar overlay pemilihan area.");
        }
        let old_bitmap = SelectObject(memory_dc, bitmap as Hgdiobj);
        let background = CreateSolidBrush(rgb(0, 0, 0));
        FillRect(memory_dc, &client, background);
        DeleteObject(background);

        let (start, current, width, height, english) = STATE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|state| {
                    (
                        state.start,
                        state.current,
                        state.screen_width,
                        state.screen_height,
                        state.english,
                    )
                })
                .unwrap_or((None, Point::default(), 0, 0, false))
        });

        let instruction = if let Some(start) = start {
            let w = (start.x - current.x).unsigned_abs();
            let h = (start.y - current.y).unsigned_abs();
            if english {
                format!("REGION  {w} × {h} px     Release mouse to confirm  ·  ESC to cancel")
            } else {
                format!("AREA  {w} × {h} px     Lepas mouse untuk memakai area  ·  ESC untuk batal")
            }
        } else if english {
            "SELECT REGION ON DESKTOP  ·  Drag on the desktop  ·  ESC to cancel".to_owned()
        } else {
            "PILIH AREA DI DESKTOP  ·  Tarik mouse pada layar asli  ·  ESC untuk batal".to_owned()
        };
        let label = wide(&instruction);
        let panel_width = ((label.len() as i32 * 8) + 34)
            .min(client.right - 32)
            .max(300);
        let panel = Rect {
            left: 16,
            top: 16,
            right: 16 + panel_width,
            bottom: 52,
        };
        let panel_brush = CreateSolidBrush(rgb(18, 27, 38));
        FillRect(memory_dc, &panel, panel_brush);
        DeleteObject(panel_brush);
        SetBkMode(memory_dc, TRANSPARENT);
        SetTextColor(memory_dc, rgb(238, 244, 250));
        let mut text_rect = Rect {
            left: panel.left + 10,
            top: panel.top + 1,
            right: panel.right - 10,
            bottom: panel.bottom - 1,
        };
        DrawTextW(
            memory_dc,
            label.as_ptr(),
            -1,
            &mut text_rect,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
        );

        if let Some(start) = start {
            let left = start.x.min(current.x).max(0);
            let top = start.y.min(current.y).max(0);
            let right = start.x.max(current.x).min(width as i32);
            let bottom = start.y.max(current.y).min(height as i32);
            if right > left && bottom > top {
                let pen = CreatePen(PS_SOLID, 3, rgb(108, 184, 230));
                let old_pen = SelectObject(memory_dc, pen);
                let old_brush = SelectObject(memory_dc, GetStockObject(NULL_BRUSH));
                Rectangle(memory_dc, left, top, right, bottom);
                let grip = CreatePen(PS_SOLID, 1, rgb(245, 249, 255));
                let previous_pen = SelectObject(memory_dc, grip);
                for (gx, gy) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
                    Rectangle(memory_dc, gx - 3, gy - 3, gx + 4, gy + 4);
                }
                SelectObject(memory_dc, previous_pen);
                DeleteObject(grip);
                SelectObject(memory_dc, old_brush);
                SelectObject(memory_dc, old_pen);
                DeleteObject(pen);
            }
        }

        let bytes = std::slice::from_raw_parts_mut(pixels as *mut u8, byte_count);
        for pixel in bytes.chunks_exact_mut(4) {
            // Transparent-looking pixels stay non-zero-alpha so Windows does
            // not pass their mouse input through to the desktop underneath.
            pixel[3] = if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                1
            } else {
                255
            };
        }

        let size = Size {
            cx: client.right,
            cy: client.bottom,
        };
        let origin = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            operation: AC_SRC_OVER,
            flags: 0,
            source_constant_alpha: 255,
            alpha_format: AC_SRC_ALPHA,
        };
        let updated = UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &origin,
            &size,
            memory_dc,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        ) != 0;

        SelectObject(memory_dc, old_bitmap);
        DeleteObject(bitmap as Hgdiobj);
        DeleteDC(memory_dc);
        if updated {
            Ok(())
        } else {
            Err("Windows gagal memperbarui tampilan overlay pemilihan area.")
        }
    }

    fn finish(hwnd: Hwnd, result: Result<Option<CaptureRegion>, String>) {
        let tx = STATE.with(|slot| {
            let mut state = slot.borrow_mut();
            state.as_mut().and_then(|current| {
                if current.completed {
                    None
                } else {
                    current.completed = true;
                    Some(current.tx.clone())
                }
            })
        });
        if let Some(tx) = tx {
            let _ = tx.send(result);
        }
        unsafe {
            DestroyWindow(hwnd);
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: Hwnd,
        message: u32,
        w: Wparam,
        l: Lparam,
    ) -> Lresult {
        match message {
            WM_ERASEBKGND => 1,
            WM_NCHITTEST => HTCLIENT,
            WM_SETCURSOR => {
                let cursor = LoadCursorW(null_mut(), IDC_CROSS as *const u16);
                SetCursor(cursor);
                1
            }
            WM_LBUTTONDOWN => {
                let point = Point {
                    x: signed_low(l),
                    y: signed_high(l),
                };
                STATE.with(|slot| {
                    if let Some(state) = slot.borrow_mut().as_mut() {
                        state.start = Some(point);
                        state.current = point;
                    }
                });
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 1);
                0
            }
            WM_MOUSEMOVE => {
                let point = Point {
                    x: signed_low(l),
                    y: signed_high(l),
                };
                let dragging = STATE.with(|slot| {
                    if let Some(state) = slot.borrow_mut().as_mut() {
                        if state.start.is_some() {
                            state.current = point;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                });
                if dragging {
                    InvalidateRect(hwnd, null(), 1);
                }
                0
            }
            WM_LBUTTONUP => {
                let end = Point {
                    x: signed_low(l),
                    y: signed_high(l),
                };
                let region = STATE.with(|slot| {
                    let state = slot.borrow();
                    state.as_ref().and_then(|state| {
                        state.start.map(|start| {
                            super::normalize_desktop_region(
                                start.x,
                                start.y,
                                end.x,
                                end.y,
                                state.screen_width,
                                state.screen_height,
                            )
                            .map_err(|error| {
                                if !state.english {
                                    return error;
                                }
                                if error == "Area terlalu kecil. Pilih minimal 64 × 64 piksel di desktop." {
                                    "The selected region is too small. Select at least 64 × 64 pixels on the desktop.".to_owned()
                                } else if error == "Resolusi monitor utama tidak valid untuk pemilihan area." {
                                    "The primary monitor resolution is invalid for region selection.".to_owned()
                                } else {
                                    error
                                }
                            })
                        })
                    })
                });
                ReleaseCapture();
                match region {
                    Some(Ok(region)) => finish(hwnd, Ok(Some(region))),
                    Some(Err(error)) => finish(hwnd, Err(error)),
                    None => finish(hwnd, Ok(None)),
                }
                0
            }
            WM_KEYDOWN if w == VK_ESCAPE => {
                finish(hwnd, Ok(None));
                0
            }
            WM_CLOSE => {
                finish(hwnd, Ok(None));
                0
            }
            WM_PAINT => {
                let mut ps: PaintStruct = zeroed();
                let _ = BeginPaint(hwnd, &mut ps);
                let result = paint_layered_overlay(hwnd, &ps);
                EndPaint(hwnd, &ps);
                if let Err(error) = result {
                    finish(hwnd, Err(error.into()));
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, w, l),
        }
    }

    pub fn run(
        screen_width: u32,
        screen_height: u32,
        english: bool,
        tx: Sender<Result<Option<CaptureRegion>, String>>,
    ) {
        if screen_width < 64 || screen_height < 64 {
            let message = if english {
                "The primary monitor resolution is invalid for region selection."
            } else {
                "Resolusi monitor utama tidak valid untuk pemilihan area."
            };
            let _ = tx.send(Err(message.into()));
            return;
        }
        let title = wide("Kaptur");
        let main_window = unsafe { FindWindowW(null(), title.as_ptr()) };
        let main_was_maximized = !main_window.is_null() && unsafe { IsZoomed(main_window) != 0 };
        if !main_window.is_null() {
            unsafe {
                ShowWindow(main_window, SW_HIDE);
            }
        }

        let class_name = wide("KapturNativeDesktopRegionSelector");
        let overlay_title = wide(if english { "Select desktop region" } else { "Pilih area desktop" });
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = WndClassW {
            style: CS_HREDRAW | CS_VREDRAW,
            wnd_proc: Some(window_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            instance,
            icon: null_mut(),
            cursor: unsafe { LoadCursorW(null_mut(), IDC_CROSS as *const u16) },
            background: null_mut(),
            menu_name: null(),
            class_name: class_name.as_ptr(),
        };
        let atom = unsafe { RegisterClassW(&class) };
        if atom == 0 {
            // ERROR_CLASS_ALREADY_EXISTS is expected on subsequent selections.
            // CreateWindowExW below remains the authoritative validation.
        }

        STATE.with(|slot| {
            *slot.borrow_mut() = Some(SelectorState {
                tx: tx.clone(),
                start: None,
                current: Point::default(),
                screen_width,
                screen_height,
                english,
                completed: false,
            });
        });

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class_name.as_ptr(),
                overlay_title.as_ptr(),
                WS_POPUP,
                0,
                0,
                screen_width as i32,
                screen_height as i32,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            )
        };
        if hwnd.is_null() {
            let _ = tx.send(Err(
                "Windows gagal membuat overlay pemilihan area desktop.".into()
            ));
            STATE.with(|slot| {
                slot.borrow_mut().take();
            });
            if !main_window.is_null() {
                unsafe {
                    ShowWindow(
                        main_window,
                        if main_was_maximized {
                            SW_SHOWMAXIMIZED
                        } else {
                            SW_RESTORE
                        },
                    );
                    SetForegroundWindow(main_window);
                }
            }
            return;
        }

        unsafe {
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS as *const u16));
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }

        let mut msg: Msg = unsafe { zeroed() };
        loop {
            let result = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
            if result <= 0 {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let was_completed = STATE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|state| state.completed)
                .unwrap_or(false)
        });
        if !was_completed {
            let _ = tx.send(Ok(None));
        }
        STATE.with(|slot| {
            slot.borrow_mut().take();
        });
        if !main_window.is_null() {
            unsafe {
                ShowWindow(
                    main_window,
                    if main_was_maximized {
                        SW_SHOWMAXIMIZED
                    } else {
                        SW_RESTORE
                    },
                );
                SetForegroundWindow(main_window);
                SetFocus(main_window);
            }
        }
    }
}
