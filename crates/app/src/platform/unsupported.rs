use std::process::ExitCode;

pub fn run() -> ExitCode {
    eprintln!("eyeprotect does not support this system yet");
    ExitCode::FAILURE
}

pub fn run_menu(_: &[String]) -> ExitCode {
    run()
}

pub fn run_settings() -> ExitCode {
    run()
}
