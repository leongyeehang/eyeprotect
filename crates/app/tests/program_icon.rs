//! The program file must carry the logo, or Explorer shows a blank icon.
#![cfg(windows)]
use std::ptr::null_mut;
use windows_sys::Win32::UI::Shell::ExtractIconExW;

#[test]
fn program_has_the_logo() {
    let path: Vec<u16> =
        env!("CARGO_BIN_EXE_eyeprotect").encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `path` ends with a zero. With index -1 this only counts icons.
    let icons = unsafe { ExtractIconExW(path.as_ptr(), -1, null_mut(), null_mut(), 0) };
    assert_eq!(icons, 1);
}
