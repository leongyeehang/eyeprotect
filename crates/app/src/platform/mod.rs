use eyeprotect_core::{engine::BreakKind, hours::LocalTime, settings::BreakStyle};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
pub use unsupported::*;
#[cfg(windows)]
pub use windows::{
    may_take_focus, run, set_up,
    settings::run as run_settings,
    tray::run as run_menu,
    update::{check_for_update, install as install_update},
};

/// What the background app needs from the operating system.
pub trait System {
    /// A clock that keeps running while the computer sleeps.
    fn now(&self) -> Duration;
    /// Time since the last input, or zero when unavailable.
    fn idle(&self) -> Duration;
    /// Whether a fullscreen app or presentation is active, or false when unavailable.
    fn fullscreen(&self) -> bool;
    fn local_time(&self) -> LocalTime;
    /// The program whose window is in front. Nothing if that cannot be told, or if it is only
    /// the taskbar or this app's own menu, which do not mean the user left their app.
    fn front_app(&self) -> Option<PathBuf>;
    /// The name people know a program by.
    fn app_title(&self, program: &Path) -> String;
    fn warn(&mut self, text: &str);
    fn play_sound(&mut self);
    fn start_break(&mut self, args: &BreakArgs) -> std::io::Result<()>;
    fn kill_break(&mut self);
    /// Whether this copy of the program starts when the user signs in.
    fn starts_at_login(&self) -> bool;
    fn set_start_at_login(&mut self, on: bool) -> std::io::Result<()>;
    /// Starts looking for a newer version. The answer comes later.
    fn check_for_update(&mut self) -> std::io::Result<()>;
}

/// What the break screen process is told to show.
#[derive(Clone, Debug, PartialEq)]
pub struct BreakArgs {
    pub length: Duration,
    pub kind: BreakKind,
    pub strict: bool,
    pub style: BreakStyle,
    pub title: String,
    pub text: String,
}
