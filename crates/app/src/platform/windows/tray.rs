//! The tray icon, its menu and its notifications.
use super::{wide, WM_TRAY};
use crate::{cli::menu_code, icon::icon_rgba};
use std::process::ExitCode;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{CreateBitmap, DeleteObject},
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};

/// Cuts text to fit a fixed-size Windows field, always ending with a zero.
fn fill(field: &mut [u16], text: &str) {
    let room = field.len() - 1;
    field.fill(0);
    for (to, from) in field[..room].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

pub struct Tray {
    window: HWND,
    icons: [HICON; 2],
    tip: String,
    dimmed: bool,
    /// False until Windows accepts the icon, which can fail while Explorer is starting.
    shown: bool,
}

impl Tray {
    pub fn new(window: HWND) -> Tray {
        let icons = [make_icon(false), make_icon(true)];
        Tray { window, icons, tip: String::new(), dimmed: false, shown: false }
    }

    /// Explorer restarted and forgot the icon. The next `update` adds it again.
    pub fn lost(&mut self) {
        self.shown = false;
    }

    /// Adds the icon if it is missing, trying again on every call until it works.
    pub fn update(&mut self, tip: String, dimmed: bool) {
        if self.shown && tip == self.tip && dimmed == self.dimmed {
            return;
        }
        (self.tip, self.dimmed) = (tip, dimmed);
        let data = self.data(NIF_ICON | NIF_MESSAGE | NIF_TIP);
        // SAFETY: `data` is fully set up by `data()`. Adding fails if the icon is already
        // there, and changing it fails if it is not, so one of the two covers each case.
        self.shown = unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0
        };
    }

    pub fn notify(&self, text: &str) {
        let mut data = self.data(NIF_INFO);
        fill(&mut data.szInfoTitle, "eyeprotect");
        fill(&mut data.szInfo, text);
        data.dwInfoFlags = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        // SAFETY: as in `update`.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        // SAFETY: an all-zero NOTIFYICONDATAW is valid.
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.window;
        data.uID = 1;
        data.uFlags = flags;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icons[usize::from(self.dimmed)];
        fill(&mut data.szTip, &self.tip);
        data
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let data = self.data(0);
        // SAFETY: the icons are not used after this.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            for icon in self.icons {
                DestroyIcon(icon);
            }
        }
    }
}

fn make_icon(dimmed: bool) -> HICON {
    // SAFETY: both bitmaps have the size and depth given. CreateIconIndirect copies them.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let mut pixels = icon_rgba(size as u32, dimmed);
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2)); // Windows wants BGRA
        let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
        let mut info: ICONINFO = zeroed();
        info.fIcon = 1;
        info.hbmMask = CreateBitmap(size, size, 1, 1, mask.as_ptr().cast());
        info.hbmColor = CreateBitmap(size, size, 1, 32, pixels.as_ptr().cast());
        let icon = CreateIconIndirect(&info);
        DeleteObject(info.hbmMask);
        DeleteObject(info.hbmColor);
        icon
    }
}

/// Shows the menu at the pointer and exits with the chosen entry. This is a process of its own
/// because the first menu makes Windows load several megabytes that it never releases.
pub fn run(lines: &[String]) -> ExitCode {
    // SAFETY: the strings outlive the calls. The menu goes away with the process.
    let chosen = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let (class, none) = (wide("STATIC"), null_mut());
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            none,
            none,
            none,
            none,
        );
        // Without this the menu would not close on a click elsewhere.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let menu = fill_menu(&mut lines.iter(), &mut 0);
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        // Lets the settings window or break screen that may open next come to the front.
        AllowSetForegroundWindow(ASFW_ANY);
        chosen
    };
    ExitCode::from(menu_code(usize::try_from(chosen).ok().filter(|n| *n > 0)))
}

/// Reads entries up to the end of this menu. Buttons are numbered from 1 across all submenus.
unsafe fn fill_menu(lines: &mut std::slice::Iter<String>, count: &mut usize) -> HMENU {
    unsafe {
        let menu = CreatePopupMenu();
        while let Some(line) = lines.next() {
            let (kind, text) = line.split_once(':').unwrap_or((line, ""));
            // A single & would underline the next letter instead of showing.
            let text = wide(&text.replace('&', "&&"));
            match kind {
                "end" => break,
                "separator" => AppendMenuW(menu, MF_SEPARATOR, 0, null_mut()),
                "submenu" => {
                    let submenu = fill_menu(lines, count);
                    AppendMenuW(menu, MF_POPUP, submenu as usize, text.as_ptr())
                }
                "button" | "ticked" => {
                    *count += 1;
                    let check = if kind == "ticked" { MF_CHECKED } else { MF_UNCHECKED };
                    AppendMenuW(menu, MF_STRING | check, *count, text.as_ptr())
                }
                _ => AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, text.as_ptr()),
            };
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_and_ends_with_zero() {
        let mut field = [7u16; 4];
        fill(&mut field, "abcdef");
        assert_eq!(field, [97, 98, 99, 0]);
        fill(&mut field, "a");
        assert_eq!(field[..2], [97, 0]);
    }
}
