//! Looks for a newer version on the project's GitHub page and installs it. Runs in processes of
//! its own, so the background app never loads anything for the network.
use super::{show_message, wide, LOGO};
use crate::update::{checksum_matches, Answer, Version, HOST, LATEST, SETUP};
use std::{
    cell::RefCell,
    env, fs, io,
    mem::{size_of, zeroed},
    path::PathBuf,
    process::{Command, ExitCode},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
};
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::*,
    Networking::WinHttp::*,
    Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{Controls::*, HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

const PORT: u16 = 443;
const SECURITY: u32 = WINHTTP_FLAG_SECURE;
/// Milliseconds without any progress before giving up.
const PATIENCE: i32 = 20_000;
/// Far more than an installer needs, so that a wrong answer cannot fill the disk.
const SIZE_LIMIT: usize = 64 * 1024 * 1024;

const YES: i32 = 100;
const NO: i32 = 101;

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut std::ffi::c_void);

impl Handle {
    fn new(raw: *mut std::ffi::c_void) -> io::Result<Handle> {
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Handle(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and is closed only here.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: BOOL) -> io::Result<()> {
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Reply {
    status: u32,
    /// Where a redirect leads. Empty if there is none.
    location: String,
    body: Vec<u8>,
}

/// Asks GitHub for a page over HTTPS. Sends nothing but the address and the name "eyeprotect".
fn get(path: &str, follow_redirects: bool) -> io::Result<Reply> {
    // SAFETY: all strings end with a zero and outlive the calls. Each buffer is passed with its
    // own size, and every handle is checked before use.
    unsafe {
        let agent = wide("eyeprotect");
        let proxy = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(agent.as_ptr(), proxy, null(), null(), 0))?;
        check(WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE))?;
        let host = wide(HOST);
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), PORT, 0))?;
        let (verb, path) = (wide("GET"), wide(path));
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            SECURITY,
        ))?;
        if !follow_redirects {
            let off = WINHTTP_DISABLE_REDIRECTS;
            let value = (&raw const off).cast();
            check(WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, value, 4))?;
        }
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;

        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let to = (&raw mut status).cast();
        check(WinHttpQueryHeaders(request.0, what, null(), to, &mut size, null_mut()))?;

        let mut text = [0u16; 512];
        let mut size = size_of::<[u16; 512]>() as u32;
        let to = text.as_mut_ptr().cast();
        let what = WINHTTP_QUERY_LOCATION;
        let found = WinHttpQueryHeaders(request.0, what, null(), to, &mut size, null_mut()) != 0;
        let length = if found { size as usize / 2 } else { 0 };
        let location = String::from_utf16_lossy(&text[..length]);

        let mut body = vec![];
        let mut part = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0;
            let room = part.len() as u32;
            check(WinHttpReadData(request.0, part.as_mut_ptr().cast(), room, &mut read))?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > SIZE_LIMIT {
                return Err(io::Error::other("the file is too large"));
            }
        }
        Ok(Reply { status, location, body })
    }
}

fn ask() -> Answer {
    let newest = get(LATEST, false).ok().and_then(|r| Version::from_release_page(&r.location));
    match newest {
        Some(version) if version > Version::current() => Answer::Newer(version),
        Some(_) => Answer::Newest,
        None => Answer::Failed,
    }
}

pub fn check_quietly() -> ! {
    // The last update's installer is no longer needed.
    let _ = fs::remove_dir_all(folder());
    std::process::exit(ask().to_code())
}

pub fn check_for_update(show: bool) -> ExitCode {
    if !show {
        check_quietly();
    }
    prepare();
    let answer = with_progress("Checking for updates\u{2026}", ask);
    match answer {
        None => {}
        Some(Answer::Newest) => {
            let text = format!("This is version {}.", Version::current());
            dialog("You have the newest version", &text, &[(YES, "OK")], None);
        }
        Some(Answer::Failed) => {
            let text = "Check your internet connection, then try again.";
            dialog("Could not check for updates", text, &[(YES, "OK")], None);
        }
        Some(Answer::Newer(version)) => {
            let title = format!("Version {version} is available");
            let text = format!("You have version {}.", Version::current());
            if dialog(&title, &text, &[(YES, "Update now"), (NO, "Not now")], None) == YES {
                return install(version);
            }
        }
    }
    ExitCode::SUCCESS
}

/// Downloads the installer, checks it and starts it. It closes and restarts the app by itself.
pub fn install(version: Version) -> ExitCode {
    prepare();
    // SAFETY: the name ends with a zero. The mutex is held until this process ends.
    let already_updating = unsafe {
        CreateMutexW(null_mut(), 0, wide(r"Local\eyeprotect-update").as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    if already_updating {
        return ExitCode::SUCCESS;
    }
    if !installed() {
        // A copy from the zip can be in any folder, so it is left to its owner.
        open_download_page();
        return ExitCode::SUCCESS;
    }
    let title = format!("Downloading version {version}\u{2026}");
    let Some(result) = with_progress(&title, move || download(version)) else {
        return ExitCode::SUCCESS;
    };
    let started = result.and_then(|setup| {
        Command::new(setup).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE"]).spawn()
    });
    if let Err(e) = started {
        let buttons = [(YES, "Open download page"), (NO, "Close")];
        if dialog("The update did not work", &format!("{e}"), &buttons, None) == YES {
            open_download_page();
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Whether the installer put this copy here, which it shows by leaving its uninstaller.
fn installed() -> bool {
    env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
}

fn folder() -> PathBuf {
    env::temp_dir().join("eyeprotect-update")
}

fn download(version: Version) -> io::Result<PathBuf> {
    let path = version.setup_path();
    let page = |path: &str| {
        let reply = get(path, true)?;
        match reply.status {
            200 => Ok(reply.body),
            status => Err(io::Error::other(format!("GitHub answered with error {status}."))),
        }
    };
    let checksum = page(&format!("{path}.sha256"))?;
    let setup = page(&path)?;
    if !checksum_matches(&String::from_utf8_lossy(&checksum), &sha256(&setup)?) {
        return Err(io::Error::other("The download was damaged, so it was not installed."));
    }
    let folder = folder();
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir(&folder)?;
    let file = folder.join(SETUP);
    fs::write(&file, setup)?;
    Ok(file)
}

fn sha256(data: &[u8]) -> io::Result<[u8; 32]> {
    let mut hash = [0; 32];
    let size = data.len() as u32; // at most SIZE_LIMIT
                                  // SAFETY: both buffers are passed with their own sizes.
    let status = unsafe {
        let (input, output) = (data.as_ptr(), hash.as_mut_ptr());
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null(), 0, input, size, output, 32)
    };
    if status != 0 {
        return Err(io::Error::other(format!("Windows could not check the file ({status:x}).")));
    }
    Ok(hash)
}

fn open_download_page() {
    let (verb, page) = (wide("open"), wide(&format!("https://{HOST}{LATEST}")));
    // SAFETY: both strings end with a zero.
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), page.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
}

fn prepare() {
    // SAFETY: no preconditions. Has no effect the second time.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Runs `work` while a small window says what is going on. Nothing if the user cancels, which
/// also ends the program soon after and `work` with it.
fn with_progress<T: Send + 'static>(
    title: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(work()));
    let result = RefCell::new(None);
    let finished = || {
        let mut result = result.borrow_mut();
        if result.is_none() {
            *result = receiver.try_recv().ok();
        }
        result.is_some()
    };
    dialog(title, "", &[(NO, "Cancel")], Some(&finished));
    result.into_inner()
}

type Finished<'a> = &'a dyn Fn() -> bool;

/// Shows a dialog and returns the chosen button. With `finished`, it shows a moving bar and
/// closes by itself.
fn dialog(title: &str, text: &str, buttons: &[(i32, &str)], finished: Option<Finished>) -> i32 {
    let labels: Vec<_> = buttons.iter().map(|(id, label)| (*id, wide(label))).collect();
    let buttons: Vec<_> = labels
        .iter()
        .map(|(id, label)| TASKDIALOG_BUTTON { nButtonID: *id, pszButtonText: label.as_ptr() })
        .collect();
    let (name, heading, content) = (wide("eyeprotect"), wide(title), wide(text));
    let mut chosen = 0;
    // SAFETY: an all-zero config is valid, and everything it points to outlives the call.
    let result = unsafe {
        let mut config: TASKDIALOGCONFIG = zeroed();
        config.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
        config.hInstance = GetModuleHandleW(null());
        config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
        config.pszWindowTitle = name.as_ptr();
        config.Anonymous1.pszMainIcon = LOGO;
        config.pszMainInstruction = heading.as_ptr();
        config.pszContent = if text.is_empty() { null() } else { content.as_ptr() };
        config.cButtons = buttons.len() as u32;
        config.pButtons = buttons.as_ptr();
        config.pfCallback = Some(dialog_event);
        if finished.is_some() {
            config.dwFlags |= TDF_SHOW_MARQUEE_PROGRESS_BAR | TDF_CALLBACK_TIMER;
        }
        config.lpCallbackData = (&raw const finished) as isize;
        TaskDialogIndirect(&config, &mut chosen, null_mut(), null_mut())
    };
    if result != S_OK {
        show_message(&format!("{title}\n\n{text}"));
    }
    chosen
}

unsafe extern "system" fn dialog_event(
    window: HWND,
    event: u32,
    _: WPARAM,
    _: LPARAM,
    data: isize,
) -> i32 {
    // SAFETY: `data` is the `finished` of the `dialog` call that is still running.
    unsafe {
        let finished = &*(data as *const Option<Finished>);
        match event as i32 {
            TDN_CREATED => {
                SetForegroundWindow(window);
                SendMessageW(window, TDM_SET_PROGRESS_BAR_MARQUEE as u32, 1, 0);
            }
            TDN_TIMER if finished.is_some_and(|finished| finished()) => {
                SendMessageW(window, TDM_CLICK_BUTTON as u32, NO as usize, 0);
            }
            _ => {}
        }
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_a_known_text() {
        let hex: String = sha256(b"abc").unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
