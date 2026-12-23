//! Answers from Windows: clock, idle time, fullscreen state and the break process.
use super::{apps, busy, login, tray::Tray, WM_BREAK_EXITED, WM_UPDATE_CHECKED};
use crate::{
    cli::to_args,
    platform::{BreakArgs, System},
    update::Answer,
};
use eyeprotect_core::{
    hours::LocalTime,
    settings::Shortcuts,
    shortcut::{Key, Shortcut},
};
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::null_mut,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::Debug::MessageBeep, SystemInformation::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

/// Both values are milliseconds since start-up and wrap around every 49.7 days.
pub fn idle_from(tick_now: u32, last_input: u32) -> Duration {
    let passed = tick_now.wrapping_sub(last_input);
    // Input can be stamped just after the clock was read, which looks like a huge gap.
    let passed = if passed > u32::MAX / 2 { 0 } else { passed };
    Duration::from_millis(passed.into())
}

/// Whether to simulate a key press to take focus. It counts as input, so doing it while
/// nobody is there would make an empty desk look busy and keep the screen awake.
pub fn may_simulate_input(idle: Duration) -> bool {
    idle < Duration::from_secs(30)
}

/// Whether Windows says a fullscreen app, game or presentation is active.
pub fn is_hold_state(q: QUERY_USER_NOTIFICATION_STATE) -> bool {
    matches!(q, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

/// Windows counts weekdays from Sunday.
pub fn local_time_from(day_of_week: u16, hour: u16, minute: u16) -> LocalTime {
    LocalTime { weekday: ((day_of_week + 6) % 7) as u8, minute: hour * 60 + minute }
}

/// The numbers that Windows sends back when the keys are pressed.
pub const PAUSE_SHORTCUT: i32 = 1;
pub const BREAK_SHORTCUT: i32 = 2;

fn held(s: Shortcut) -> HOT_KEY_MODIFIERS {
    let flags = [(s.ctrl, MOD_CONTROL), (s.alt, MOD_ALT), (s.shift, MOD_SHIFT), (s.win, MOD_WIN)];
    flags.iter().filter(|f| f.0).fold(MOD_NOREPEAT, |all, f| all | f.1)
}

/// Windows numbers letters and digits like their characters.
fn key(s: Shortcut) -> u32 {
    match s.key {
        Key::Letter(c) => c.into(),
        Key::Function(n) => u32::from(VK_F1) + u32::from(n) - 1,
    }
}

/// Whether no app has taken these keys, this one included.
pub fn is_free(s: Shortcut) -> bool {
    const TEST: i32 = 3;
    // SAFETY: without a window, the keys belong to this thread, and only until the next line.
    unsafe {
        let free = RegisterHotKey(null_mut(), TEST, held(s), key(s)) != 0;
        UnregisterHotKey(null_mut(), TEST);
        free
    }
}

/// A helper process, and the wait that reports when it closes.
pub struct Running {
    child: Child,
    wait: HANDLE,
}

impl Running {
    /// Starts this program again with `args`. `exited` is called on another thread, with
    /// `window`, once it closes.
    pub fn start(args: &[String], window: HWND, exited: WAITORTIMERCALLBACK) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?).args(args).spawn()?;
        let mut wait = null_mut();
        // SAFETY: the process handle stays open until `finish` ends the wait.
        let ok = unsafe {
            let process = child.as_raw_handle();
            RegisterWaitForSingleObject(
                &mut wait,
                process,
                exited,
                window,
                INFINITE,
                WT_EXECUTEONLYONCE,
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            return Err(error);
        }
        Ok(Running { child, wait })
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn has_exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// Stops waiting and returns the exit code.
    pub fn finish(mut self) -> u32 {
        // SAFETY: `wait` came from RegisterWaitForSingleObject and is released only here.
        // INVALID_HANDLE_VALUE lets a callback in progress finish first.
        unsafe { UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE) };
        self.child.wait().ok().and_then(|s| s.code()).unwrap_or(1) as u32
    }
}

pub struct WindowsSystem {
    window: HWND,
    pub tray: Tray,
    running: Option<Running>,
    /// The helper that looks for a newer version.
    checking: Option<Running>,
}

impl WindowsSystem {
    pub fn new(window: HWND) -> WindowsSystem {
        let tray = Tray::new(window);
        WindowsSystem { window, tray, running: None, checking: None }
    }

    /// The answer of the update helper, once it has closed.
    pub fn take_update_answer(&mut self) -> Option<Answer> {
        let checking = self.checking.take_if(|r| r.has_exited())?;
        Some(Answer::from_code(checking.finish()))
    }

    /// The exit code of the break screen, if one is open and has closed by itself.
    pub fn take_exit(&mut self) -> Option<u32> {
        let closed = |r: &mut Running| matches!(r.child.try_wait(), Ok(Some(_)));
        self.running.take_if(closed).map(Running::finish)
    }
}

/// Time since the last key press or mouse movement.
pub fn idle() -> Duration {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: `cbSize` is set as required.
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return Duration::ZERO;
        }
        idle_from(GetTickCount(), info.dwTime)
    }
}

unsafe extern "system" fn break_exited(window: *mut c_void, _: u8) {
    // SAFETY: posting a message is allowed from any thread.
    unsafe { PostMessageW(window, WM_BREAK_EXITED, 0, 0) };
}

unsafe extern "system" fn update_checked(window: *mut c_void, _: u8) {
    // SAFETY: as above.
    unsafe { PostMessageW(window, WM_UPDATE_CHECKED, 0, 0) };
}

impl System for WindowsSystem {
    fn now(&self) -> Duration {
        // SAFETY: no preconditions. This clock includes time spent asleep.
        Duration::from_millis(unsafe { GetTickCount64() })
    }

    fn idle(&self) -> Duration {
        idle()
    }

    fn fullscreen(&self) -> bool {
        let mut state = 0;
        // SAFETY: writes one value to the pointer.
        let result = unsafe { SHQueryUserNotificationState(&mut state) };
        result == S_OK && is_hold_state(state)
    }

    fn calling_app(&self) -> Option<PathBuf> {
        busy::ask_for_call().and_then(apps::path_of)
    }

    fn video_playing(&self) -> bool {
        busy::ask_for_video()
    }

    fn do_not_disturb(&self) -> bool {
        busy::do_not_disturb()
    }

    fn local_time(&self) -> LocalTime {
        // SAFETY: SYSTEMTIME is plain numbers, filled in by the call.
        let t = unsafe {
            let mut t: SYSTEMTIME = std::mem::zeroed();
            GetLocalTime(&mut t);
            t
        };
        local_time_from(t.wDayOfWeek, t.wHour, t.wMinute)
    }

    fn front_app(&self) -> Option<PathBuf> {
        apps::front()
    }

    fn app_title(&self, program: &Path) -> String {
        apps::title(program)
    }

    fn warn(&mut self, text: &str) {
        self.tray.notify(text);
    }

    fn play_sound(&mut self, file: &str) {
        if file.is_empty() {
            // SAFETY: no preconditions.
            unsafe { MessageBeep(MB_ICONASTERISK) };
        } else if let Ok(exe) = std::env::current_exe() {
            // The libraries for sound files would stay in memory here.
            let _ = Command::new(exe).args(["--play-sound", file]).spawn();
        }
    }

    fn run_script(&mut self, line: &str, about: &[(&str, &str)]) -> io::Result<()> {
        let shell = std::env::var_os("ComSpec").unwrap_or("cmd.exe".into());
        // With /s, exactly the outer quotes are removed, so the line may have its own.
        Command::new(shell)
            .raw_arg(format!("/d /s /c \"{line}\""))
            .envs(about.iter().copied())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
    }

    fn start_break(&mut self, args: &BreakArgs) -> io::Result<()> {
        self.running = Some(Running::start(&to_args(args), self.window, Some(break_exited))?);
        Ok(())
    }

    fn show_note(&mut self, args: &BreakArgs) {
        // Nobody waits for it. If it cannot start, the next one may.
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).args(to_args(args)).spawn();
        }
    }

    fn set_shortcuts(&mut self, shortcuts: &Shortcuts) -> Vec<Shortcut> {
        let mut refused = vec![];
        // Both go first, because the new keys of one may be the old keys of the other.
        for id in [PAUSE_SHORTCUT, BREAK_SHORTCUT] {
            // SAFETY: the window belongs to this thread. Removing one that is not there is fine.
            unsafe { UnregisterHotKey(self.window, id) };
        }
        for (id, keys) in
            [(PAUSE_SHORTCUT, shortcuts.pause), (BREAK_SHORTCUT, shortcuts.take_break)]
        {
            // SAFETY: the window belongs to this thread.
            let ok = unsafe {
                keys.is_none_or(|k| RegisterHotKey(self.window, id, held(k), key(k)) != 0)
            };
            if !ok {
                refused.extend(keys);
            }
        }
        refused
    }

    fn kill_break(&mut self) {
        if let Some(mut running) = self.running.take() {
            let _ = running.child.kill();
            running.finish();
        }
    }

    fn starts_at_login(&self) -> bool {
        login::enabled()
    }

    fn set_start_at_login(&mut self, on: bool) -> io::Result<()> {
        login::set(on)
    }

    fn check_for_update(&mut self) -> io::Result<()> {
        let args = ["--check-update".to_string()];
        self.checking = Some(Running::start(&args, self.window, Some(update_checked))?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_survives_tick_wraparound() {
        assert_eq!(idle_from(5000, 2000), Duration::from_secs(3));
        assert_eq!(idle_from(5, u32::MAX - 4), Duration::from_millis(10));
    }

    #[test]
    fn input_newer_than_the_clock_reading_is_not_idle() {
        assert_eq!(idle_from(1000, 1016), Duration::ZERO);
    }

    #[test]
    fn input_is_not_simulated_at_an_empty_desk() {
        assert!(may_simulate_input(Duration::from_secs(29)));
        assert!(!may_simulate_input(Duration::from_secs(30)));
    }

    #[test]
    fn shortcuts_become_windows_keys() {
        let keys = Shortcut::parse("Ctrl+Alt+P").unwrap();
        assert_eq!((held(keys), key(keys)), (MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x50));
        let keys = Shortcut::parse("Shift+Win+F12").unwrap();
        assert_eq!((held(keys), key(keys)), (MOD_NOREPEAT | MOD_SHIFT | MOD_WIN, 0x7B));
    }

    #[test]
    fn hold_states() {
        for q in [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE] {
            assert!(is_hold_state(q), "{q}");
        }
        for q in [QUNS_NOT_PRESENT, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME, QUNS_APP] {
            assert!(!is_hold_state(q), "{q}");
        }
    }

    #[test]
    fn weeks_start_on_monday() {
        assert_eq!(local_time_from(1, 0, 5), LocalTime { weekday: 0, minute: 5 });
        assert_eq!(local_time_from(0, 23, 59), LocalTime { weekday: 6, minute: 1439 });
    }
}
