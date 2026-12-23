//! Start at login, through the current user's Run key.
use super::wide;
use std::{io, mem::size_of_val, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, System::Registry::*};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "eyeprotect";

/// The path is quoted because it may contain spaces.
pub fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// True only if the entry points at this copy of the program.
pub fn enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let wanted = wide(&command(&exe));
    let mut found = vec![0u16; wanted.len()];
    let mut size = size_of_val(&found[..]) as u32;
    // SAFETY: `size` is the size of `found` in bytes, and both names end with a zero.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            found.as_mut_ptr().cast(),
            &mut size,
        )
    };
    result == ERROR_SUCCESS && found == wanted
}

pub fn set(on: bool) -> io::Result<()> {
    let (key, value) = (wide(KEY), wide(VALUE));
    // SAFETY: all strings end with a zero, and the size given is that of `data` in bytes.
    let result = unsafe {
        if on {
            let data = wide(&command(&std::env::current_exe()?));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                size_of_val(&data[..]) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr())
        }
    };
    match result {
        ERROR_SUCCESS => Ok(()),
        ERROR_FILE_NOT_FOUND if !on => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_command_is_quoted() {
        let exe = Path::new(r"C:\Program Files\eye protect\eyeprotect.exe");
        assert_eq!(command(exe), r#""C:\Program Files\eye protect\eyeprotect.exe""#);
    }
}
