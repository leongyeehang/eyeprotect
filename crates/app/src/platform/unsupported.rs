//! Parts that a system does not have yet.
use crate::update::Version;
use std::process::ExitCode;

fn unsupported() -> ExitCode {
    eprintln!("eyeprotect cannot do this on this system yet");
    ExitCode::FAILURE
}

#[cfg(not(target_os = "macos"))]
pub fn run(_updated: bool) -> ExitCode {
    unsupported()
}

pub fn run_menu(_: &[String]) -> ExitCode {
    unsupported()
}

#[cfg(not(target_os = "macos"))]
pub fn run_settings() -> ExitCode {
    unsupported()
}

pub fn check_for_update(_show: bool) -> ExitCode {
    unsupported()
}

pub fn find_call() -> ExitCode {
    unsupported()
}

pub fn find_video() -> ExitCode {
    unsupported()
}

pub fn install_update(_: Version) -> ExitCode {
    unsupported()
}

pub fn set_up(_login: bool, _updates: bool) -> ExitCode {
    unsupported()
}

pub fn control(_: crate::control::Control) -> ExitCode {
    unsupported()
}

pub fn play_sound(_file: &str) -> ExitCode {
    unsupported()
}
