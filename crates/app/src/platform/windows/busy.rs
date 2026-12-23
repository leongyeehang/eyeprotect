//! Whether the user is on a call, watching a video, or does not want to be disturbed.
//! Nothing here listens or records: Windows already knows, and this only asks.
//!
//! The questions about sound and video load libraries that would stay in memory, so a helper
//! process asks them. It answers with its exit code in a few hundredths of a second.
use super::wide;
use std::{
    mem::{size_of, transmute},
    os::windows::io::AsRawHandle,
    process::{Command, ExitCode},
    ptr::null_mut,
};
use windows::{
    core::{Interface, Result},
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Players,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{Media::Audio::*, System::Com::*},
};
use windows_sys::Win32::{
    Foundation::NTSTATUS,
    System::{LibraryLoader::*, Power::*, Threading::WaitForSingleObject},
};

/// Added to an answer, to keep it clear of the codes of a failure or a crash.
const ANSWER: u32 = 1 << 30;
/// The background app waits for a helper, so a stuck one must not hold it up for long.
const PATIENCE: u32 = 2000;

/// The process that is using the microphone.
pub fn ask_for_call() -> Option<u32> {
    ask("--find-call")
}

pub fn ask_for_video() -> bool {
    ask("--find-video").is_some()
}

fn ask(question: &str) -> Option<u32> {
    let mut helper = Command::new(std::env::current_exe().ok()?).arg(question).spawn().ok()?;
    // SAFETY: the handle belongs to `helper`, which outlives the wait.
    if unsafe { WaitForSingleObject(helper.as_raw_handle(), PATIENCE) } != 0 {
        let _ = helper.kill();
    }
    answer_from(helper.wait().ok()?.code()? as u32)
}

fn answer_from(code: u32) -> Option<u32> {
    (code & 0xC000_0000 == ANSWER).then_some(code & !ANSWER)
}

/// Runs as a helper process.
pub fn find_call() -> ExitCode {
    reply(recording_process().ok().flatten())
}

/// Runs as a helper process.
pub fn find_video() -> ExitCode {
    // Music leaves the screen free to turn off, and a video does not. Browsers call both music.
    let playing = screen_is_kept_on() && media_is_playing().unwrap_or(false);
    reply(playing.then_some(0))
}

fn reply(answer: Option<u32>) -> ExitCode {
    match answer {
        // `ExitCode` only holds small numbers.
        Some(answer) => std::process::exit((ANSWER | answer & (ANSWER - 1)) as i32),
        None => ExitCode::SUCCESS,
    }
}

/// The first process with a running recording, on any microphone.
fn recording_process() -> Result<Option<u32>> {
    // SAFETY: plain COM calls on this thread. Every object is released when dropped.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let microphones = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for n in 0..microphones.GetCount()? {
            let manager: IAudioSessionManager2 = microphones.Item(n)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for n in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(n)?.cast()?;
                if session.GetState()? == AudioSessionStateActive {
                    return Ok(Some(session.GetProcessId()?));
                }
            }
        }
        Ok(None)
    }
}

fn screen_is_kept_on() -> bool {
    let mut state = 0u32;
    // SAFETY: the size given is that of `state`.
    let result = unsafe {
        let out = (&raw mut state).cast();
        CallNtPowerInformation(SystemExecutionState, null_mut(), 0, out, size_of::<u32>() as u32)
    };
    result == 0 && state & ES_DISPLAY_REQUIRED != 0
}

fn media_is_playing() -> Result<bool> {
    for player in Players::RequestAsync()?.join()?.GetSessions()? {
        if player.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Windows has no documented way to ask this. If this one ever goes away, the answer is no.
pub fn do_not_disturb() -> bool {
    type Query = unsafe extern "system" fn(
        *const u64,
        *const u8,
        *const u8,
        *mut u32,
        *mut u32,
        *mut u32,
    ) -> NTSTATUS;
    /// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED: 0 is off, 1 priority only, 2 alarms only.
    const ACTIVE_PROFILE: u64 = 0x0D83_063E_A3BF_1C75;
    let (mut stamp, mut profile, mut size) = (0, 0u32, size_of::<u32>() as u32);
    // SAFETY: the function has had this signature since Windows 8, and `size` is that of
    // `profile`.
    let result = unsafe {
        let library = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        let Some(query) = GetProcAddress(library, c"NtQueryWnfStateData".as_ptr().cast()) else {
            return false;
        };
        let query: Query = transmute(query);
        query(&ACTIVE_PROFILE, null_mut(), null_mut(), &mut stamp, &mut profile, &mut size)
    };
    result == 0 && size == 4 && profile != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_answers_count() {
        assert_eq!(answer_from(ANSWER), Some(0));
        assert_eq!(answer_from(ANSWER | 15324), Some(15324));
        for code in [0, 1, 101, 0xC000_0005, u32::MAX] {
            assert_eq!(answer_from(code), None, "{code:x}");
        }
    }

    #[test]
    fn windows_answers() {
        // Only that asking works at all: build machines may have no sound.
        println!("recording: {:?}, playing: {:?}", recording_process(), media_is_playing());
        println!("screen on: {}, quiet: {}", screen_is_kept_on(), do_not_disturb());
    }
}
