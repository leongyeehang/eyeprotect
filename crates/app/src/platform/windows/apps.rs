//! Which programs are open or in front, and what people call them.
use super::wide;
use std::{
    ffi::c_void,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Storage::FileSystem::*,
    System::Threading::*,
    UI::WindowsAndMessaging::*,
};

/// Store apps are drawn inside a window that belongs to this program.
const STORE_FRAME: &str = "ApplicationFrameHost.exe";

/// Parts of the Windows shell that open over an app without the user leaving it.
const PASSING: [&str; 5] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
];

/// The program in front, or nothing for the taskbar and this app's own menu.
pub fn front() -> Option<PathBuf> {
    let mut class = [0u16; 64];
    // SAFETY: the size given is that of `class`. A null window gives an empty name.
    let (window, length) = unsafe {
        let window = GetForegroundWindow();
        (window, GetClassNameW(window, class.as_mut_ptr(), class.len() as i32))
    };
    let class = String::from_utf16_lossy(&class[..length as usize]);
    let program = of_window(window)?;
    let own = std::env::current_exe().is_ok_and(|own| own == program);
    (!is_passing(&class, own)).then_some(program)
}

/// The settings window counts as an app of its own, because people stay in it.
fn is_passing(class: &str, own: bool) -> bool {
    PASSING.contains(&class) || (own && class != super::settings::WINDOW)
}

/// The program that owns a window.
pub fn of_window(window: HWND) -> Option<PathBuf> {
    let owner = process_of(window);
    let program = path_of(owner)?;
    if !is_named(&program, STORE_FRAME) {
        return Some(program);
    }
    let mut search = Search { owner, found: 0 };
    // SAFETY: `search` outlives the call, which runs the callback on this thread.
    unsafe { EnumChildWindows(window, Some(find_other_owner), &raw mut search as LPARAM) };
    path_of(search.found)
}

pub fn is_named(program: &Path, name: &str) -> bool {
    program.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name))
}

struct Search {
    owner: u32,
    found: u32,
}

unsafe extern "system" fn find_other_owner(window: HWND, data: LPARAM) -> i32 {
    // SAFETY: `data` is the `Search` passed by `of_window`.
    let search = unsafe { &mut *(data as *mut Search) };
    let process = process_of(window);
    if process != search.owner {
        search.found = process;
    }
    i32::from(search.found == 0)
}

fn process_of(window: HWND) -> u32 {
    let mut id = 0;
    // SAFETY: writes one number. A window that is gone leaves it at zero.
    unsafe { GetWindowThreadProcessId(window, &mut id) };
    id
}

pub fn path_of(process: u32) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: `length` is the size of `buffer`, and the handle is closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length);
        CloseHandle(handle);
        (ok != 0).then(|| std::ffi::OsString::from_wide(&buffer[..length as usize]).into())
    }
}

/// The program's own description, such as "Google Chrome", or its file name without `.exe`.
pub fn title(program: &Path) -> String {
    let stem = || program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    description(program).filter(|d| !d.is_empty()).unwrap_or_else(stem)
}

fn description(program: &Path) -> Option<String> {
    let path = wide(&program.to_string_lossy());
    // SAFETY: `data` is as large as Windows asked for, and outlives the values read from it.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (languages, bytes) = version_value(&data, r"\VarFileInfo\Translation")?;
        if bytes < 4 {
            return None;
        }
        let language = languages.cast::<u16>().read_unaligned();
        let page = languages.cast::<u16>().add(1).read_unaligned();
        let name = format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription");
        let (text, length) = version_value(&data, &name)?;
        let text: Vec<u16> =
            (0..length as usize).map(|n| text.cast::<u16>().add(n).read_unaligned()).collect();
        let text = String::from_utf16_lossy(&text);
        Some(text.split('\0').next().unwrap_or_default().trim().to_string())
    }
}

/// SAFETY: `data` must hold a complete version block. The pointer points into it.
unsafe fn version_value(data: &[u8], name: &str) -> Option<(*const c_void, u32)> {
    let (mut value, mut length) = (null_mut(), 0);
    let found = unsafe {
        VerQueryValueW(data.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length)
    };
    (found != 0 && !value.is_null()).then_some((value.cast_const(), length))
}

/// Programs with a window the user could switch to, without repeats.
pub fn open() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = vec![];
    // SAFETY: `found` outlives the call, which runs the callback on this thread.
    unsafe { EnumWindows(Some(collect), &raw mut found as LPARAM) };
    found
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
    // SAFETY: `data` is the list passed by `open`. The queries accept any window.
    unsafe {
        let found = &mut *(data as *mut Vec<PathBuf>);
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        let tool = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        let switchable = IsWindowVisible(window) != 0
            && cloaked == 0
            && !tool
            && GetWindow(window, GW_OWNER).is_null()
            && GetWindowTextLengthW(window) > 0;
        if switchable {
            if let Some(program) = of_window(window) {
                let skip = is_named(&program, "explorer.exe")
                    || std::env::current_exe().is_ok_and(|own| own == program);
                if !skip && !found.iter().any(|p| p.file_name() == program.file_name()) {
                    found.push(program);
                }
            }
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_ignore_case() {
        assert!(is_named(Path::new(r"C:\Apps\Zoom.exe"), "zoom.EXE"));
        assert!(!is_named(Path::new(r"C:\zoom.exe\other.exe"), "zoom.exe"));
    }

    #[test]
    fn titles_come_from_the_program_or_its_name() {
        let notepad = Path::new(r"C:\Windows\System32\cmd.exe");
        assert_eq!(title(notepad), "Windows Command Processor");
        assert_eq!(title(Path::new(r"C:\gone\Old Game.exe")), "Old Game");
    }

    #[test]
    fn open_apps_and_the_front_one_are_real_programs() {
        let open = open();
        println!("front: {:?}", front().map(|p| title(&p)));
        println!("open: {:?}", open.iter().map(|p| title(p)).collect::<Vec<_>>());
        assert!(open.iter().chain(&front()).all(|p| p.is_file()));
    }

    #[test]
    fn taskbar_and_own_menu_are_passing() {
        assert!(is_passing("Shell_TrayWnd", false) && is_passing("Static", true));
        for (class, own) in [("Chrome_WidgetWin_1", false), ("Progman", false), ("Static", false)] {
            assert!(!is_passing(class, own), "{class}");
        }
        assert!(!is_passing("eyeprotect-settings", true));
    }

    #[test]
    fn own_process_has_a_path() {
        assert_eq!(path_of(std::process::id()), std::env::current_exe().ok());
        assert_eq!(of_window(null_mut()), None);
    }
}
