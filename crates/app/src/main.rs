// Without this, Windows would open a console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

use eyeprotect::{break_screen, cli, platform};
use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::parse_args(std::env::args().skip(1)) {
        Ok(cli::Mode::Background) => platform::run(false),
        Ok(cli::Mode::Updated) => platform::run(true),
        Ok(cli::Mode::CheckForUpdate { show }) => platform::check_for_update(show),
        Ok(cli::Mode::InstallUpdate(version)) => platform::install_update(version),
        Ok(cli::Mode::Setup { login, updates }) => platform::set_up(login, updates),
        Ok(cli::Mode::BreakScreen(args)) => break_screen::run(args),
        Ok(cli::Mode::Menu(lines)) => platform::run_menu(&lines),
        Ok(cli::Mode::Settings) => platform::run_settings(),
        Ok(cli::Mode::Version) => {
            use_parent_console();
            println!("eyeprotect {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Err(message) => {
            use_parent_console();
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// Lets a windowed program print to the terminal it was started from.
fn use_parent_console() {
    #[cfg(windows)]
    // SAFETY: no preconditions. Fails harmlessly when there is no terminal.
    unsafe {
        use windows_sys::Win32::System::Console::*;
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
