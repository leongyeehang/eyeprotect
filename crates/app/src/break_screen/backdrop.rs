//! Window effects that differ between systems: screen copy, opacity and quiet showing.
pub use imp::*;

#[cfg(windows)]
mod imp {
    use crate::break_screen::blur::Image;
    use std::{mem::size_of, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        Graphics::{Dwm::*, Gdi::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };
    use winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    };

    /// Copies part of the screen into memory. The copy never leaves this process.
    pub fn capture(x: i32, y: i32, width: u32, height: u32) -> Option<Image> {
        let count = width as usize * height as usize;
        if count == 0 {
            return None;
        }
        // SAFETY: every handle is checked before use and released below. The bitmap
        // is 32 bits per pixel, so it holds exactly `count` u32 values.
        unsafe {
            let screen = GetDC(null_mut());
            let memory = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // negative: first row is the top
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut image = None;
            if !bitmap.is_null() && !bits.is_null() {
                let old = SelectObject(memory, bitmap);
                let copied =
                    BitBlt(memory, 0, 0, width as i32, height as i32, screen, x, y, SRCCOPY);
                GdiFlush();
                if copied != 0 {
                    let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), count).to_vec();
                    image = Some(Image { width, height, pixels });
                }
                SelectObject(memory, old);
                DeleteObject(bitmap);
            }
            DeleteDC(memory);
            ReleaseDC(null_mut(), screen);
            image
        }
    }

    /// The user's picture, cut to the shape of the monitor.
    pub fn picture(file: &str, width: u32, height: u32) -> Option<Image> {
        crate::platform::picture::load(file, width, height)
    }

    pub fn animations_enabled() -> bool {
        let mut on = 1i32;
        // SAFETY: this query writes one BOOL to the pointer.
        unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
        }
        on != 0
    }

    /// The main monitor without the taskbar: x, y, width, height.
    pub fn work_area() -> Option<(i32, i32, i32, i32)> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: this query writes one RECT to the pointer.
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
        (ok != 0).then_some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    /// Shows a hidden window fully transparent, above everything. winit would reset these
    /// styles if it showed the window itself.
    pub fn show_transparent(window: &Window, take_focus: bool) {
        let Some(hwnd) = handle(window) else { return };
        let simulate_input = crate::platform::may_take_focus();
        // SAFETY: `hwnd` belongs to a live window on this thread.
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            style |= WS_EX_LAYERED | WS_EX_TOOLWINDOW;
            style &= !WS_EX_APPWINDOW;
            if !take_focus {
                style |= WS_EX_NOACTIVATE;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
            SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            if take_focus {
                // Windows only lets a background process take focus after input, so tap Alt.
                let key = |flags| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_MENU,
                            wScan: 0,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                let tap = [key(0), key(KEYEVENTF_KEYUP)];
                if simulate_input {
                    SendInput(2, tap.as_ptr(), size_of::<INPUT>() as i32);
                }
                SetForegroundWindow(hwnd);
                // If Windows refuses, it flashes the window instead. Each flash looks like
                // losing focus, which would cancel holding Esc or the button to exit.
                let stop = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd,
                    dwFlags: FLASHW_STOP,
                    uCount: 0,
                    dwTimeout: 0,
                };
                FlashWindowEx(&stop);
            }
        }
    }

    /// Puts a window exactly here. winit can leave it shifted when monitors differ in scaling.
    pub fn place(window: &Window, at: PhysicalPosition<i32>, size: PhysicalSize<u32>) {
        if let Some(hwnd) = handle(window) {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let (w, h) = (size.width as i32, size.height as i32);
            // SAFETY: `hwnd` belongs to a live window on this thread.
            unsafe { SetWindowPos(hwnd, null_mut(), at.x, at.y, w, h, flags) };
        }
    }

    /// Rounds the window's corners on Windows 11. Older versions keep them square.
    pub fn round_corners(window: &Window) {
        if let Some(hwnd) = handle(window) {
            let round = DWMWCP_ROUND;
            let attribute = DWMWA_WINDOW_CORNER_PREFERENCE as u32;
            // SAFETY: `round` is the four-byte value that this attribute expects.
            unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const round).cast(), 4) };
        }
    }

    pub fn let_clicks_through(window: &Window) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: `hwnd` belongs to a live window on this thread.
            unsafe {
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_TRANSPARENT as isize;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            }
        }
    }

    pub fn set_opacity(window: &Window, alpha: u8) {
        if let Some(hwnd) = handle(window) {
            // SAFETY: `hwnd` belongs to a live window on this thread.
            unsafe { SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) };
        }
    }

    fn handle(window: &Window) -> Option<HWND> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::break_screen::blur::Image;
    use winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        window::Window,
    };

    pub fn picture(_file: &str, _width: u32, _height: u32) -> Option<Image> {
        None
    }

    pub fn capture(_x: i32, _y: i32, _width: u32, _height: u32) -> Option<Image> {
        None
    }

    pub fn animations_enabled() -> bool {
        false
    }

    pub fn work_area() -> Option<(i32, i32, i32, i32)> {
        None
    }

    pub fn show_transparent(window: &Window, take_focus: bool) {
        window.set_visible(true);
        if take_focus {
            window.focus_window();
        }
    }

    pub fn place(window: &Window, at: PhysicalPosition<i32>, size: PhysicalSize<u32>) {
        window.set_outer_position(at);
        let _ = window.request_inner_size(size);
    }

    pub fn round_corners(_window: &Window) {}

    pub fn let_clicks_through(_window: &Window) {}

    pub fn set_opacity(_window: &Window, _alpha: u8) {}
}
