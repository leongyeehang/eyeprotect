use crate::update::Version;
use std::process::ExitCode;

fn unsupported() -> ExitCode {
    eprintln!("eyeprotect does not support this system yet");
    ExitCode::FAILURE
}

pub fn run(_updated: bool) -> ExitCode {
    unsupported()
}

pub fn run_menu(_: &[String]) -> ExitCode {
    unsupported()
}

pub fn run_settings() -> ExitCode {
    unsupported()
}

pub fn check_for_update(_show: bool) -> ExitCode {
    unsupported()
}

pub fn install_update(_: Version) -> ExitCode {
    unsupported()
}

pub fn set_up(_login: bool, _updates: bool) -> ExitCode {
    unsupported()
}
