//! Answers from macOS: clock, idle time, fullscreen state and the break process.
use super::{login, tray::Tray};
use crate::{
    cli::to_args,
    platform::{BreakArgs, System},
};
use eyeprotect_core::{hours::LocalTime, settings::Shortcuts, shortcut::Shortcut};
use objc2::{
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_foundation::{MainThreadMarker, NSArray, NSDictionary, NSNumber, NSString};
use std::{
    io,
    mem::zeroed,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

type WindowInfo = NSDictionary<NSString, AnyObject>;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> *mut NSArray<WindowInfo>;
}
#[link(name = "AppKit", kind = "framework")]
extern "C" {
    fn NSBeep();
}

/// A place on the desktop in points, counted from the top left of the main screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Whether a window fills a screen. Beside a camera notch, fullscreen apps start below it, where
/// a maximised window can also be, but then the menu bar is still there.
pub fn covers(window: Area, screen: Area, notch: f64, menu_bar: bool) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    let sides = near(window.x, screen.x) && near(window.width, screen.width);
    let bottom = near(window.y + window.height, screen.y + screen.height);
    let top =
        near(window.y, screen.y) || (notch > 0.0 && !menu_bar && near(window.y, screen.y + notch));
    sides && bottom && top
}

/// Whether the app in front fills this screen. Games may put their window above the normal layer.
fn filled(front: i32, windows: &[(i32, i64, Area)], screen: Area, notch: f64) -> bool {
    const NORMAL: i64 = 0;
    const MENU_BAR: i64 = 24;
    let at_top = |a: &Area| a.x == screen.x && a.y == screen.y;
    let menu_bar = windows.iter().any(|(_, layer, a)| *layer == MENU_BAR && at_top(a));
    windows.iter().any(|(program, layer, area)| {
        *program == front && *layer >= NORMAL && covers(*area, screen, notch, menu_bar)
    })
}

/// Unix counts weekdays from Sunday.
pub fn local_time_from(weekday: i32, hour: i32, minute: i32) -> LocalTime {
    LocalTime { weekday: ((weekday + 6) % 7) as u8, minute: (hour * 60 + minute) as u16 }
}

pub struct MacSystem {
    mtm: MainThreadMarker,
    pub tray: Tray,
    running: Option<Child>,
    /// Notes and scripts. They stay in the process list until someone asks how they ended.
    helpers: Vec<Child>,
}

impl MacSystem {
    pub fn new(mtm: MainThreadMarker, tray: Tray) -> MacSystem {
        MacSystem { mtm, tray, running: None, helpers: vec![] }
    }

    /// Whether a break screen is open.
    pub fn showing_break(&mut self) -> bool {
        self.running.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// The exit code of the break screen, if one was open and has closed by itself.
    pub fn take_exit(&mut self) -> Option<u32> {
        let closed = |child: &mut Child| !matches!(child.try_wait(), Ok(None));
        let mut child = self.running.take_if(closed)?;
        Some(child.wait().ok().and_then(|s| s.code()).unwrap_or(1) as u32)
    }

    /// Lets go of helpers that have closed.
    pub fn tidy(&mut self) {
        self.helpers.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }

    /// The screens, each with the height of its camera notch.
    fn screens(&self) -> Vec<(Area, f64)> {
        let screens = NSScreen::screens(self.mtm);
        let main_height = screens.first().map_or(0.0, |s| s.frame().size.height);
        let area = |s: &NSScreen| {
            let f = s.frame();
            let y = main_height - f.origin.y - f.size.height; // macOS counts from the bottom
            let area = Area { x: f.origin.x, y, width: f.size.width, height: f.size.height };
            // SAFETY: only asked if this version of macOS knows it.
            let notch = unsafe {
                if s.respondsToSelector(sel!(safeAreaInsets)) {
                    s.safeAreaInsets().top
                } else {
                    0.0
                }
            };
            (area, notch)
        };
        screens.iter().map(area).collect()
    }
}

/// Every visible window as its program, layer and place. Needs no permission, unlike the names.
fn windows() -> Vec<(i32, i64, Area)> {
    const ON_SCREEN: u32 = 1;
    const NO_DESKTOP: u32 = 16;
    // SAFETY: the list is ours to release, and is an array of dictionaries with text keys.
    let list = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(ON_SCREEN | NO_DESKTOP, 0)) };
    let Some(list) = list else { return vec![] };
    let read = |info: &WindowInfo| {
        let number = |from: &WindowInfo, key: &str| {
            let value = from.get(&NSString::from_str(key))?;
            // SAFETY: the documentation promises numbers for the keys used here.
            Some(unsafe { &*(value as *const AnyObject).cast::<NSNumber>() }.as_f64())
        };
        let bounds = info.get(&NSString::from_str("kCGWindowBounds"))?;
        // SAFETY: as above, a dictionary with four numbers.
        let bounds = unsafe { &*(bounds as *const AnyObject).cast::<WindowInfo>() };
        let area = Area {
            x: number(bounds, "X")?,
            y: number(bounds, "Y")?,
            width: number(bounds, "Width")?,
            height: number(bounds, "Height")?,
        };
        let layer = number(info, "kCGWindowLayer")? as i64;
        Some((number(info, "kCGWindowOwnerPID")? as i32, layer, area))
    };
    list.iter().filter_map(read).collect()
}

impl System for MacSystem {
    fn now(&self) -> Duration {
        // SAFETY: plain numbers, filled in by the call. On macOS this clock includes time asleep.
        let time = unsafe {
            let mut time: libc::timespec = zeroed();
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time);
            time
        };
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }

    fn idle(&self) -> Duration {
        const SESSION: i32 = 0;
        const ANY_INPUT: u32 = u32::MAX;
        // SAFETY: no preconditions.
        let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(SESSION, ANY_INPUT) };
        Duration::try_from_secs_f64(seconds).unwrap_or_default()
    }

    fn fullscreen(&self) -> bool {
        // SAFETY: no preconditions.
        let front = unsafe {
            NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier())
        };
        let Some(front) = front else { return false };
        let windows = windows();
        self.screens().into_iter().any(|(screen, notch)| filled(front, &windows, screen, notch))
    }

    // Calls, videos, Do Not Disturb, chosen apps, shortcuts and updates are not supported yet.
    fn calling_app(&self) -> Option<PathBuf> {
        None
    }

    fn video_playing(&self) -> bool {
        false
    }

    fn do_not_disturb(&self) -> bool {
        false
    }

    fn front_app(&self) -> Option<PathBuf> {
        None
    }

    fn app_title(&self, program: &Path) -> String {
        program.file_stem().unwrap_or_default().to_string_lossy().into()
    }

    fn set_shortcuts(&mut self, _: &Shortcuts) -> Vec<Shortcut> {
        vec![]
    }

    fn check_for_update(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn local_time(&self) -> LocalTime {
        // SAFETY: plain numbers and pointers, filled in by the calls.
        let t = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = zeroed();
            libc::localtime_r(&now, &mut t);
            t
        };
        local_time_from(t.tm_wday, t.tm_hour, t.tm_min)
    }

    /// The menu bar counts down instead, because notifications need permission.
    fn warn(&mut self, _: &str) {}

    /// Only the usual sound for now.
    fn play_sound(&mut self, _: &str) {
        // SAFETY: no preconditions.
        unsafe { NSBeep() };
    }

    fn run_script(&mut self, line: &str, about: &[(&str, &str)]) -> io::Result<()> {
        let script = Command::new("/bin/sh")
            .args(["-c", line])
            .envs(about.iter().copied())
            // Otherwise macOS would end it together with an app that was started at login.
            .process_group(0)
            .stdin(Stdio::null())
            .spawn()?;
        self.helpers.push(script);
        Ok(())
    }

    fn start_break(&mut self, args: &BreakArgs) -> io::Result<()> {
        let exe = std::env::current_exe()?;
        self.running = Some(Command::new(exe).args(to_args(args)).spawn()?);
        Ok(())
    }

    fn kill_break(&mut self) {
        if let Some(mut child) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn show_note(&mut self, args: &BreakArgs) {
        // If it cannot start, the next one may.
        let exe = std::env::current_exe();
        let note = exe.and_then(|exe| Command::new(exe).args(to_args(args)).spawn());
        self.helpers.extend(note);
    }

    fn starts_at_login(&self) -> bool {
        login::enabled()
    }

    fn set_start_at_login(&mut self, on: bool) -> io::Result<()> {
        login::set(on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 };

    fn from_top(y: f64) -> Area {
        Area { y, height: SCREEN.height - y, ..SCREEN }
    }

    #[test]
    fn only_a_window_that_fills_the_screen_is_fullscreen() {
        assert!(covers(SCREEN, SCREEN, 0.0, false));
        assert!(!covers(from_top(25.0), SCREEN, 0.0, true), "maximised");
        assert!(!covers(Area { width: 756.0, ..SCREEN }, SCREEN, 0.0, false), "half");
        assert!(!covers(Area { x: 1512.0, ..SCREEN }, SCREEN, 0.0, false), "other screen");
    }

    #[test]
    fn fullscreen_starts_below_a_notch() {
        assert!(covers(from_top(32.0), SCREEN, 32.0, false));
        assert!(!covers(from_top(32.0), SCREEN, 32.0, true), "maximised");
        assert!(!covers(from_top(32.0), SCREEN, 0.0, false), "no notch");
    }

    #[test]
    fn games_above_other_windows_are_fullscreen() {
        let shown = |program, layer| filled(7, &[(program, layer, SCREEN)], SCREEN, 0.0);
        assert!(shown(7, 0) && shown(7, 2_147_483_628));
        assert!(!shown(7, -2_147_483_603), "the desktop");
        assert!(!shown(8, 0), "not in front");
    }

    #[test]
    fn weeks_start_on_monday() {
        assert_eq!(local_time_from(1, 0, 5), LocalTime { weekday: 0, minute: 5 });
        assert_eq!(local_time_from(0, 23, 59), LocalTime { weekday: 6, minute: 1439 });
    }
}
