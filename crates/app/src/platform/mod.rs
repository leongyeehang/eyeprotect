use eyeprotect_core::{
    engine::{BreakKind, Nudge},
    hours::LocalTime,
    settings::{BreakStyle, Shortcuts},
    shortcut::Shortcut,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
pub use macos::{run, settings::run as run_settings};
#[cfg(not(windows))]
pub use unsupported::*;
#[cfg(windows)]
pub use windows::{
    busy::{find_call, find_video},
    control, may_take_focus, picture, run, set_up,
    settings::run as run_settings,
    sound::play as play_sound,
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
    /// The app that is using the microphone. Takes a moment, so ask only when it matters.
    fn calling_app(&self) -> Option<PathBuf>;
    /// Whether a video is playing. Takes a moment too.
    fn video_playing(&self) -> bool;
    fn do_not_disturb(&self) -> bool;
    fn local_time(&self) -> LocalTime;
    /// The program whose window is in front. Nothing if that cannot be told, or if it is only
    /// the taskbar or this app's own menu, which do not mean the user left their app.
    fn front_app(&self) -> Option<PathBuf>;
    /// The name people know a program by.
    fn app_title(&self, program: &Path) -> String;
    fn warn(&mut self, text: &str);
    /// Plays a sound file, or the usual sound of the system if the name is empty.
    fn play_sound(&mut self, file: &str);
    /// Runs a command of the user's, with extra environment variables.
    fn run_script(&mut self, line: &str, about: &[(&str, &str)]) -> std::io::Result<()>;
    fn start_break(&mut self, args: &BreakArgs) -> std::io::Result<()>;
    fn kill_break(&mut self);
    /// Shows a small reminder that goes away by itself.
    fn show_note(&mut self, args: &BreakArgs);
    /// Replaces the keys that work in any app. Returns those another app already uses.
    fn set_shortcuts(&mut self, shortcuts: &Shortcuts) -> Vec<Shortcut>;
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
    /// Whether Snooze is offered.
    pub snooze: bool,
    /// A small reminder that only shows its title and cannot be clicked.
    pub note: Option<Nudge>,
    /// Show eye exercises instead of the words.
    pub guide: bool,
    /// A picture to use instead of the blurred screen, or empty.
    pub picture: String,
    pub style: BreakStyle,
    pub title: String,
    pub text: String,
}
