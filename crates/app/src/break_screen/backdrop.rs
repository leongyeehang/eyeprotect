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
        error::EventLoopError,
        event_loop::EventLoop,
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    };

    /// Whether the break takes the keyboard makes no difference here.
    pub fn event_loop(_take_focus: bool) -> Result<EventLoop<()>, EventLoopError> {
        EventLoop::new()
    }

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

    /// The system does this by itself.
    pub fn give_back_focus() {}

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

#[cfg(target_os = "macos")]
mod imp {
    use crate::break_screen::blur::Image;
    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSColor, NSRunningApplication, NSScreen,
        NSView, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
    };
    use objc2_foundation::{CGFloat, MainThreadMarker, NSPoint, NSRect, NSSize};
    use std::cell::RefCell;
    use winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        error::EventLoopError,
        event_loop::EventLoop,
        platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS},
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    };

    thread_local! {
        /// The app that was in front before the break.
        static LEFT: RefCell<Option<Retained<NSRunningApplication>>> = const { RefCell::new(None) };
    }

    /// The level of screen savers: above the menu bar and the Dock.
    const ABOVE_EVERYTHING: isize = 1000;
    const CORNER_RADIUS: CGFloat = 12.0;

    /// Without a Dock icon or menus. Only a full screen break may come to the front.
    pub fn event_loop(take_focus: bool) -> Result<EventLoop<()>, EventLoopError> {
        if take_focus {
            // Noted now, because starting the loop already brings this program to the front.
            // SAFETY: no preconditions.
            LEFT.set(unsafe { NSWorkspace::sharedWorkspace().frontmostApplication() });
        }
        EventLoop::builder()
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_default_menu(false)
            .with_activate_ignoring_other_apps(take_focus)
            .build()
    }

    /// Not supported yet.
    pub fn picture(_file: &str, _width: u32, _height: u32) -> Option<Image> {
        None
    }

    /// Never copies the screen, because macOS asks the user for permission first.
    pub fn capture(_x: i32, _y: i32, _width: u32, _height: u32) -> Option<Image> {
        None
    }

    pub fn animations_enabled() -> bool {
        // SAFETY: no preconditions.
        unsafe { !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() }
    }

    /// The main monitor without the menu bar and the Dock, in pixels from its top left.
    pub fn work_area() -> Option<(i32, i32, i32, i32)> {
        let screen = main_screen()?;
        let (all, free) = (screen.frame(), screen.visibleFrame());
        let scale = screen.backingScaleFactor();
        let top = all.size.height - free.origin.y - free.size.height;
        let pixels = |points: CGFloat| (points * scale).round() as i32;
        Some((
            pixels(free.origin.x),
            pixels(top),
            pixels(free.size.width),
            pixels(free.size.height),
        ))
    }

    /// Shows a hidden window fully transparent, above everything, also over fullscreen apps.
    /// winit would bring this program to the front if it showed the window itself.
    pub fn show_transparent(window: &Window, take_focus: bool) {
        let Some(w) = ns_window(window) else { return };
        // SAFETY: called on the main thread, with a live window.
        unsafe {
            if w.isOpaque() {
                // Only the popup has round corners. On a whole screen, the shadow is just a line.
                w.setHasShadow(false);
            }
            w.setAlphaValue(0.0);
            w.setLevel(ABOVE_EVERYTHING);
            w.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            w.orderFrontRegardless();
        }
        if take_focus {
            if let Some(mtm) = MainThreadMarker::new() {
                #[allow(deprecated)] // the new way does not come to the front by itself
                NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            }
            w.makeKeyAndOrderFront(None);
        }
    }

    /// Returns to the app that the break came in front of. macOS may choose another one.
    pub fn give_back_focus() {
        if let (Some(app), Some(mtm)) = (LEFT.take(), MainThreadMarker::new()) {
            // The user may have moved on to another app during the break.
            // SAFETY: called on the main thread.
            unsafe {
                if NSApplication::sharedApplication(mtm).isActive() {
                    app.activateWithOptions(NSApplicationActivationOptions(0));
                }
            }
        }
    }

    /// Puts a window exactly here. winit converts positions with the scale of the wrong monitor
    /// when monitors differ in scaling.
    pub fn place(window: &Window, at: PhysicalPosition<i32>, size: PhysicalSize<u32>) {
        let (Some(w), Some(main)) = (ns_window(window), main_screen()) else { return };
        // The popup belongs to the main monitor, and only a break covers a whole one.
        let scale = window
            .available_monitors()
            .find(|m| m.position() == at && m.size() == size)
            .map_or(main.backingScaleFactor(), |m| m.scale_factor());
        let points = |pixels: f64| pixels / scale;
        let (width, height) = (points(size.width.into()), points(size.height.into()));
        // macOS counts from the bottom of the main monitor.
        let bottom = main.frame().size.height - points(at.y.into()) - height;
        let origin = NSPoint::new(points(at.x.into()), bottom);
        w.setFrame_display(NSRect::new(origin, NSSize::new(width, height)), true);
    }

    pub fn round_corners(window: &Window) {
        let (Some(w), Some(view)) = (ns_window(window), ns_view(window)) else { return };
        w.setOpaque(false);
        // SAFETY: called on the main thread. The view has a layer, because it is drawn on
        // through one, and layers have both properties.
        unsafe {
            w.setBackgroundColor(Some(&NSColor::clearColor()));
            let layer: Option<Retained<objc2::runtime::NSObject>> =
                objc2::msg_send_id![&view, layer];
            if let Some(layer) = layer {
                let _: () = objc2::msg_send![&layer, setCornerRadius: CORNER_RADIUS];
                let _: () = objc2::msg_send![&layer, setMasksToBounds: true];
            }
        }
    }

    pub fn let_clicks_through(window: &Window) {
        if let Some(w) = ns_window(window) {
            w.setIgnoresMouseEvents(true);
        }
    }

    pub fn set_opacity(window: &Window, alpha: u8) {
        if let Some(w) = ns_window(window) {
            // SAFETY: called on the main thread, with a live window.
            unsafe { w.setAlphaValue(CGFloat::from(alpha) / 255.0) };
        }
    }

    /// The one with the menu bar in the settings of the displays, where positions start.
    fn main_screen() -> Option<Retained<NSScreen>> {
        NSScreen::screens(MainThreadMarker::new()?).first_retained()
    }

    fn ns_view(window: &Window) -> Option<Retained<NSView>> {
        match window.window_handle().ok()?.as_raw() {
            // SAFETY: winit gives a pointer to the live view of this window.
            RawWindowHandle::AppKit(h) => unsafe { Retained::retain(h.ns_view.as_ptr().cast()) },
            _ => None,
        }
    }

    fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
        ns_view(window)?.window()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use crate::break_screen::blur::Image;
    use winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        error::EventLoopError,
        event_loop::EventLoop,
        window::Window,
    };

    /// Whether the break takes the keyboard makes no difference here.
    pub fn event_loop(_take_focus: bool) -> Result<EventLoop<()>, EventLoopError> {
        EventLoop::new()
    }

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

    /// The system does this by itself.
    pub fn give_back_focus() {}

    pub fn place(window: &Window, at: PhysicalPosition<i32>, size: PhysicalSize<u32>) {
        window.set_outer_position(at);
        let _ = window.request_inner_size(size);
    }

    pub fn round_corners(_window: &Window) {}

    pub fn let_clicks_through(_window: &Window) {}

    pub fn set_opacity(_window: &Window, _alpha: u8) {}
}
