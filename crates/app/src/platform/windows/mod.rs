//! The Windows background app: one hidden window, one timer, one tray icon.
mod apps;
mod login;
pub mod settings;
mod system;
pub mod tray;

use crate::{
    app::{App, Request},
    cli::menu_number,
    menu::{self, Action, Item},
    settings_store::SettingsStore,
};
use std::{
    cell::{Cell, RefCell},
    mem::zeroed,
    path::PathBuf,
    process::ExitCode,
    ptr::null_mut,
};
use system::{Running, WindowsSystem};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_BREAK_EXITED: u32 = WM_APP + 2;
const WM_MENU_EXITED: u32 = WM_APP + 4;
/// Sent by the settings window after it saves.
const WM_SETTINGS_CHANGED: u32 = WM_APP + 3;
const CLASS: &str = "eyeprotect";
const TIMER: usize = 1;

thread_local! {
    static APP: RefCell<Option<App<WindowsSystem>>> = const { RefCell::new(None) };
    /// The open menu, and what its entries do.
    static MENU: RefCell<Option<(Vec<Item>, Running)>> = const { RefCell::new(None) };
    /// Kept outside `APP` so it can be set even while the app is busy.
    static ICON_LOST: Cell<bool> = const { Cell::new(false) };
    /// Sent by Explorer when it starts, and so also after it crashes.
    static TASKBAR_CREATED: u32 =
        // SAFETY: the name ends with a zero.
        unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
}

/// Whether the break screen may simulate a key press to take the keyboard.
pub fn may_take_focus() -> bool {
    system::may_simulate_input(system::idle())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn settings_path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(folder).join(r"eyeprotect\settings.toml"))
}

pub fn run() -> ExitCode {
    let name = wide(CLASS);
    // SAFETY: plain window set-up on this thread. All strings outlive the calls.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Held until the process ends.
        CreateMutexW(null_mut(), 0, wide(r"Local\eyeprotect-single-instance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            show_message("eyeprotect is already running. Look for the eye icon in the tray.");
            return ExitCode::SUCCESS;
        }
        let Some(path) = settings_path() else {
            show_message("eyeprotect could not find your settings folder (APPDATA is not set).");
            return ExitCode::FAILURE;
        };

        let instance = GetModuleHandleW(null_mut());
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance;
        class.lpszClassName = name.as_ptr();
        RegisterClassW(&class);
        // A real hidden window, because message-only windows miss power and Explorer messages.
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if window.is_null() {
            return ExitCode::FAILURE;
        }

        // Lets Explorer reach this window even when the app runs as administrator.
        let created = TASKBAR_CREATED.with(|m| *m);
        ChangeWindowMessageFilterEx(window, created, MSGFLT_ALLOW, null_mut());

        let store = SettingsStore::open(path);
        APP.set(Some(App::new(WindowsSystem::new(window), store)));
        with_app(window, App::check);

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
        APP.set(None); // removes the tray icon
    }
    ExitCode::SUCCESS
}

/// Runs `f`, then updates the tray and sets the timer for the next check.
fn with_app<R>(window: HWND, f: impl FnOnce(&mut App<WindowsSystem>) -> R) -> Option<R> {
    APP.with(|cell| {
        // Windows can deliver a message while another is being handled. Try again shortly.
        let Ok(mut slot) = cell.try_borrow_mut() else {
            // SAFETY: `window` belongs to this thread.
            unsafe { SetTimer(window, TIMER, 100, None) };
            return None;
        };
        let app = slot.as_mut()?;
        let result = f(app);
        app.refresh_tray();
        let wait = app.next_check().as_millis().clamp(10, 60_000) as u32;
        // SAFETY: as above. Setting a timer that exists replaces it.
        unsafe { SetTimer(window, TIMER, wait, None) };
        Some(result)
    })
}

impl App<WindowsSystem> {
    /// Collects a closed break screen before anything else, so a missed message does no harm.
    fn check(&mut self) {
        if let Some(code) = self.system_mut().take_exit() {
            self.break_exited(code);
        }
        self.tick();
    }

    fn refresh_tray(&mut self) {
        let (tip, resting) = (self.status(), self.resting());
        if ICON_LOST.take() {
            self.system_mut().tray.lost();
        }
        self.system_mut().tray.update(tip, resting);
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER | WM_BREAK_EXITED => {
            with_app(window, App::check);
        }
        WM_POWERBROADCAST if w as u32 == PBT_APMRESUMEAUTOMATIC => {
            with_app(window, App::check);
        }
        WM_MENU_EXITED => menu_closed(window),
        WM_SETTINGS_CHANGED => {
            with_app(window, |app| {
                app.action(Action::Reload);
                app.check();
            });
        }
        WM_TRAY if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP) => open_menu(window),
        // SAFETY: `window` belongs to this thread.
        WM_CLOSE => unsafe {
            with_app(window, |app| app.action(Action::Quit));
            DestroyWindow(window);
        },
        // SAFETY: no preconditions.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if message == TASKBAR_CREATED.with(|m| *m) => {
            ICON_LOST.set(true);
            with_app(window, |_| ());
        }
        // SAFETY: passes on exactly what was received.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

fn open_menu(window: HWND) {
    match MENU.with_borrow_mut(|m| m.as_mut().map(|(_, running)| running.has_exited())) {
        // A click on the icon while the menu is open only closes it.
        Some(false) => return,
        // Closed a moment ago, and its message is still on the way.
        Some(true) => return menu_closed(window),
        None => {}
    }
    let items = with_app(window, |app| {
        // Picks up edits made to the file by hand.
        app.action(Action::Reload);
        app.check();
        app.menu()
    });
    let Some(items) = items else { return };
    let mut args = vec!["--menu".to_string()];
    args.extend(menu::to_lines(&items));
    match Running::start(&args, window, Some(menu_exited)) {
        Ok(running) => {
            // The click on the icon gave this process the right to come to the front. Pass it on.
            // SAFETY: no preconditions.
            unsafe { AllowSetForegroundWindow(running.id()) };
            MENU.set(Some((items, running)));
        }
        Err(e) => show_message(&format!("The menu could not open: {e}")),
    }
}

/// Runs on a system thread when the menu closes.
unsafe extern "system" fn menu_exited(window: *mut std::ffi::c_void, _: u8) {
    // SAFETY: posting to a window that is gone fails harmlessly.
    unsafe { PostMessageW(window, WM_MENU_EXITED, 0, 0) };
}

fn menu_closed(window: HWND) {
    // Never wait here for a menu that is still open.
    let closed = MENU.with_borrow_mut(|m| m.take_if(|(_, running)| running.has_exited()));
    let Some((items, running)) = closed else { return };
    let chosen = menu_number(running.finish()).and_then(|n| menu::action_at(&items, n));
    let Some(action) = chosen else { return };
    match with_app(window, |app| app.action(action)) {
        Some(Request::OpenSettings) => settings::open(),
        Some(Request::Tell(text)) => show_message(&text),
        // SAFETY: `window` belongs to this thread.
        Some(Request::Quit) => unsafe {
            DestroyWindow(window);
        },
        _ => {}
    }
}

fn show_message(text: &str) {
    let flags = MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND;
    // SAFETY: both strings end with a zero.
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("eyeprotect").as_ptr(), flags) };
}
