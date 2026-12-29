//! Raw Win32 FFI for the arena window (user32 / gdi32 / kernel32 / winmm).
//!
//! Only the declarations the arena needs; structs follow the Windows SDK x64
//! layout and are asserted in the tests at the bottom. Callers wrap every
//! call in a short `unsafe` block with a `SAFETY` note.

#![allow(non_snake_case)]
#![allow(dead_code)]

use core::ffi::c_void;

pub type Hwnd = *mut c_void;
pub type Hdc = *mut c_void;
pub type Hinstance = *mut c_void;
pub type Hicon = *mut c_void;
pub type Hcursor = *mut c_void;
pub type Hbrush = *mut c_void;
pub type Hpen = *mut c_void;
pub type Hfont = *mut c_void;
pub type Hbitmap = *mut c_void;
pub type Hgdiobj = *mut c_void;
pub type Hmenu = *mut c_void;
pub type Lpcwstr = *const u16;

pub type Wndproc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;

pub const SW_SHOW: i32 = 5;
pub const PM_REMOVE: u32 = 0x0001;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_LBUTTONDOWN: u32 = 0x0201;

pub const VK_ESCAPE: usize = 0x1B;
pub const IDC_ARROW: usize = 32512;
pub const CS_HREDRAW: u32 = 0x0002;
pub const CS_VREDRAW: u32 = 0x0001;

pub const SRCCOPY: u32 = 0x00CC_0020;
pub const NULL_PEN: i32 = 8;
pub const NULL_BRUSH: i32 = 5;
pub const PS_SOLID: i32 = 0;
pub const TRANSPARENT: i32 = 1;

pub const FW_NORMAL: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;
pub const FW_BOLD: i32 = 700;

pub const DEFAULT_CHARSET: u32 = 1;
pub const OUT_DEFAULT_PRECIS: u32 = 0;
pub const CLIP_DEFAULT_PRECIS: u32 = 0;
pub const CLEARTYPE_QUALITY: u32 = 5;
pub const DEFAULT_PITCH: u32 = 0;
pub const FF_DONTCARE: u32 = 0;

pub const DIB_RGB_COLORS: u32 = 0;
pub const BI_RGB: u32 = 0;

pub const DT_LEFT: u32 = 0x0000_0000;
pub const DT_RIGHT: u32 = 0x0000_0002;
pub const DT_CENTER: u32 = 0x0000_0001;
pub const DT_VCENTER: u32 = 0x0000_0004;
pub const DT_SINGLELINE: u32 = 0x0000_0020;
pub const DT_NOCLIP: u32 = 0x0000_0100;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// x64 `MSG`: hwnd (8), message (4) + pad (4), wParam (8), lParam (8),
/// time (4), pt (8), lPrivate (4) -> 48 bytes.
#[repr(C)]
pub struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub w_param: usize,
    pub l_param: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

/// x64 `WNDCLASSEXW` = 80 bytes.
#[repr(C)]
pub struct WndClassExW {
    pub cb_size: u32,
    pub style: u32,
    pub lpfn_wnd_proc: Option<Wndproc>,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: Hinstance,
    pub h_icon: Hicon,
    pub h_cursor: Hcursor,
    pub hbr_background: Hbrush,
    pub lpsz_menu_name: Lpcwstr,
    pub lpsz_class_name: Lpcwstr,
    pub h_icon_sm: Hicon,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BitmapInfoHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pels_per_meter: i32,
    pub y_pels_per_meter: i32,
    pub clr_used: u32,
    pub clr_important: u32,
}

/// `BITMAPINFO`: 40-byte header plus one palette entry (unused for 32 bpp).
#[repr(C)]
pub struct BitmapInfo {
    pub header: BitmapInfoHeader,
    pub colors: [u32; 1],
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(module_name: Lpcwstr) -> Hinstance;
    fn GetLastError() -> u32;
}

#[link(name = "user32")]
extern "system" {
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn RegisterClassExW(class: *const WndClassExW) -> u16;
    pub fn CreateWindowExW(
        ex_style: u32,
        class_name: Lpcwstr,
        window_name: Lpcwstr,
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
    pub fn ShowWindow(hwnd: Hwnd, cmd_show: i32) -> i32;
    pub fn UpdateWindow(hwnd: Hwnd) -> i32;
    pub fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    pub fn SetFocus(hwnd: Hwnd) -> Hwnd;
    pub fn GetForegroundWindow() -> Hwnd;
    pub fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    pub fn TranslateMessage(msg: *const Msg) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
    pub fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    pub fn PostQuitMessage(exit_code: i32);
    pub fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub fn GetDC(hwnd: Hwnd) -> Hdc;
    pub fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    pub fn GetCursorPos(point: *mut Point) -> i32;
    pub fn SetCursorPos(x: i32, y: i32) -> i32;
    pub fn SetCursor(cursor: Hcursor) -> Hcursor;
    pub fn LoadCursorW(instance: Hinstance, name: Lpcwstr) -> Hcursor;
    pub fn ValidateRect(hwnd: Hwnd, rect: *const Rect) -> i32;
    pub fn FillRect(hdc: Hdc, rect: *const Rect, brush: Hbrush) -> i32;
    pub fn DrawTextW(hdc: Hdc, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    pub fn CreateDIBSection(
        hdc: Hdc,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> Hbitmap;
    pub fn SelectObject(hdc: Hdc, object: Hgdiobj) -> Hgdiobj;
    pub fn DeleteObject(object: Hgdiobj) -> i32;
    pub fn DeleteDC(hdc: Hdc) -> i32;
    pub fn BitBlt(
        dst: Hdc,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Hdc,
        src_x: i32,
        src_y: i32,
        rop: u32,
    ) -> i32;
    pub fn CreateSolidBrush(color: u32) -> Hbrush;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> Hpen;
    pub fn GetStockObject(index: i32) -> Hgdiobj;
    pub fn Ellipse(hdc: Hdc, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn Rectangle(hdc: Hdc, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn RoundRect(
        hdc: Hdc,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        width: i32,
        height: i32,
    ) -> i32;
    pub fn Polygon(hdc: Hdc, points: *const Point, count: i32) -> i32;
    pub fn Polyline(hdc: Hdc, points: *const Point, count: i32) -> i32;
    pub fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
    pub fn SetTextColor(hdc: Hdc, color: u32) -> u32;
    #[allow(clippy::too_many_arguments)]
    pub fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: Lpcwstr,
    ) -> Hfont;
}

#[link(name = "winmm")]
extern "system" {
    pub fn timeBeginPeriod(period: u32) -> u32;
    pub fn timeEndPeriod(period: u32) -> u32;
}

/// NUL-terminated UTF-16 encoding of `text`.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `GetLastError` for the calling thread.
pub fn last_error() -> u32 {
    // SAFETY: GetLastError has no preconditions and always succeeds.
    unsafe { GetLastError() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_struct_layout_sizes_match_sdk_x64() {
        assert_eq!(std::mem::size_of::<Point>(), 8);
        assert_eq!(std::mem::size_of::<Rect>(), 16);
        assert_eq!(std::mem::size_of::<Msg>(), 48);
        assert_eq!(std::mem::size_of::<WndClassExW>(), 80);
        assert_eq!(std::mem::size_of::<BitmapInfoHeader>(), 40);
        assert_eq!(std::mem::size_of::<BitmapInfo>(), 44);
    }

    #[test]
    fn msg_and_wndclassex_offsets_match_sdk_x64() {
        assert_eq!(std::mem::offset_of!(Msg, hwnd), 0);
        assert_eq!(std::mem::offset_of!(Msg, message), 8);
        assert_eq!(std::mem::offset_of!(Msg, w_param), 16);
        assert_eq!(std::mem::offset_of!(Msg, l_param), 24);
        assert_eq!(std::mem::offset_of!(Msg, time), 32);
        assert_eq!(std::mem::offset_of!(Msg, pt), 36);
        assert_eq!(std::mem::offset_of!(Msg, private), 44);
        assert_eq!(std::mem::offset_of!(WndClassExW, lpfn_wnd_proc), 8);
        assert_eq!(std::mem::offset_of!(WndClassExW, h_instance), 24);
        assert_eq!(std::mem::offset_of!(WndClassExW, h_cursor), 40);
        assert_eq!(std::mem::offset_of!(WndClassExW, hbr_background), 48);
        assert_eq!(std::mem::offset_of!(WndClassExW, lpsz_class_name), 64);
        assert_eq!(std::mem::offset_of!(WndClassExW, h_icon_sm), 72);
    }

    #[test]
    fn wide_adds_a_nul_terminator() {
        let encoded = wide("AIMFORGE Arena");
        assert_eq!(encoded.len(), 15);
        assert_eq!(encoded.last().copied(), Some(0));
    }
}
