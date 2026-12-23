//! Plays a sound file. Runs in a process of its own, which ends with the sound.
use super::wide;
use std::{process::ExitCode, ptr::null_mut};
use windows_sys::Win32::Media::Multimedia::mciSendStringW;

pub fn play(file: &str) -> ExitCode {
    let send = |command: &str| {
        // SAFETY: the command ends with a zero, and no answer is asked for.
        unsafe { mciSendStringW(wide(command).as_ptr(), null_mut(), 0, null_mut()) == 0 }
    };
    // A quote cannot be part of a file name, and would end the name early.
    let played = !file.contains('"')
        && send(&format!("open \"{file}\" type mpegvideo alias sound"))
        && send("play sound wait");
    if played {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
