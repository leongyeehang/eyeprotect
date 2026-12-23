//! The settings window. Runs in a process of its own, so it only uses memory while open.
//! Each control saves its own value to the settings file and tells the background app.
use super::{apps, login, settings_path, show_message, wide, CLASS, LOGO, WM_SETTINGS_CHANGED};
use crate::{
    settings_form::{self as form, AppRow},
    settings_store::SettingsStore,
};
use eyeprotect_core::settings::{BreakStyle, Change, Message, Settings, MESSAGE_LIMIT};
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    ptr::null_mut,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Com::*, LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{
        Controls::{Dialogs::*, *},
        HiDpi::*,
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus},
        Shell::ShellExecuteW,
        WindowsAndMessaging::*,
    },
};

pub const WINDOW: &str = "eyeprotect-settings";
const SAVE_TIMER: usize = 1;
const SAVE_DELAY: u32 = 500;
/// Numbers wait longer, so that "4" is not used while someone is typing "45".
const NUMBER_DELAY: u32 = 2000;
/// Client area before display scaling.
const SIZE: (i32, i32) = (888, 608);

const EVERY_BAR: u16 = 100;
const EVERY: u16 = 101;
const LENGTH_BAR: u16 = 102;
const LENGTH: u16 = 103;
const FULLSCREEN: u16 = 104;
const POPUP: u16 = 105;
/// Six boxes in the order of `MESSAGES`.
const WORDS: u16 = 110;
const HOLD: u16 = 120;
const PAUSE: u16 = 121;
const APPS: u16 = 122;
const ADD_APP: u16 = 123;
const LONG: u16 = 130;
const HOURS: u16 = 131;
const SOUND: u16 = 132;
const STRICT: u16 = 133;
const LOGIN: u16 = 134;
const UPDATES: u16 = 135;
const STATUS: u16 = 140;
const OPEN_FILE: u16 = 141;
const NOTE: u16 = 0;

// Two values that `windows-sys` leaves out or keeps elsewhere.
const SS_NOPREFIX: u32 = 0x80;
const TBM_GETPOS: u32 = WM_USER;

const MESSAGES: [Message; 6] = [
    Message::ShortTitle,
    Message::ShortText,
    Message::ShortReminder,
    Message::LongTitle,
    Message::LongText,
    Message::LongReminder,
];

struct Form {
    store: SettingsStore,
    rows: Vec<AppRow>,
    /// Edited, but not saved yet.
    pending: Vec<u16>,
    fonts: [HFONT; 2],
}

thread_local! {
    static FORM: RefCell<Option<Form>> = const { RefCell::new(None) };
    /// Set while the program itself changes controls, so that is not taken for user input.
    static FILLING: Cell<bool> = const { Cell::new(false) };
    /// The control to go back to when the window comes to the front again.
    static FOCUSED: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// Opens the window, or brings an open one to the front.
pub fn open() {
    if focus_open_window() {
        return;
    }
    let started =
        std::env::current_exe().and_then(|exe| Command::new(exe).arg("--settings").spawn());
    if let Err(e) = started {
        show_message(&format!("The settings window could not open: {e}"));
    }
}

fn focus_open_window() -> bool {
    // SAFETY: the name ends with a zero, and the window is checked before use.
    unsafe {
        let window = FindWindowW(wide(WINDOW).as_ptr(), null_mut());
        if window.is_null() {
            return false;
        }
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
        true
    }
}

pub fn run() -> ExitCode {
    // SAFETY: plain window set-up on this thread. All strings outlive the calls.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if focus_open_window() {
            return ExitCode::SUCCESS;
        }
        let Some(path) = settings_path() else {
            show_message("eyeprotect could not find your settings folder (APPDATA is not set).");
            return ExitCode::FAILURE;
        };
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let kinds = ICC_BAR_CLASSES | ICC_LISTVIEW_CLASSES | ICC_STANDARD_CLASSES;
        let controls =
            INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: kinds };
        InitCommonControlsEx(&controls);

        let instance = GetModuleHandleW(null_mut());
        let name = wide(WINDOW);
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance;
        class.lpszClassName = name.as_ptr();
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        class.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
        class.hIcon = LoadIconW(instance, LOGO);
        RegisterClassW(&class);
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("eyeprotect settings").as_ptr(),
            FRAME,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            SIZE.0,
            SIZE.1,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if window.is_null() {
            return ExitCode::FAILURE;
        }
        let store = SettingsStore::open(path);
        FORM.set(Some(Form { store, rows: vec![], pending: vec![], fonts: [null_mut(); 2] }));
        create_controls(window);
        arrange(window, GetDpiForWindow(window), None);
        FOCUSED.set(GetDlgItem(window, EVERY.into()));
        with_form(|f| f.load(window));
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    ExitCode::SUCCESS
}

const FRAME: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

struct Control {
    id: u16,
    class: &'static str,
    text: &'static str,
    style: u32,
    /// Left, top, width and height before display scaling.
    place: (i32, i32, i32, i32),
    heading: bool,
}

/// Every control, in the order that Tab visits them. A label comes right before its control,
/// which is how screen readers find its name.
fn controls() -> Vec<Control> {
    const CHECK: u32 = BS_AUTOCHECKBOX as u32 | WS_TABSTOP;
    const RADIO: u32 = BS_AUTORADIOBUTTON as u32;
    const PUSH: u32 = BS_PUSHBUTTON as u32 | WS_TABSTOP;
    const EDIT: u32 = ES_AUTOHSCROLL as u32 | WS_TABSTOP | WS_BORDER;
    const DIGITS: u32 = EDIT | ES_NUMBER as u32 | ES_RIGHT as u32;
    const BAR: u32 = TBS_NOTICKS | WS_TABSTOP;
    const LIST: u32 = LVS_REPORT
        | LVS_NOCOLUMNHEADER
        | LVS_SINGLESEL
        | LVS_SHOWSELALWAYS
        | WS_TABSTOP
        | WS_BORDER;
    let mut all = vec![];
    let mut add = |id, class, text, style, place| {
        all.push(Control { id, class, text, style, place, heading: false });
    };
    let (l, r) = (24, 468);
    let label = "STATIC";
    let plain = SS_NOPREFIX;

    add(NOTE, label, "Take a break every", plain, (l, 57, 136, 22));
    add(EVERY_BAR, "msctls_trackbar32", "", BAR, (l + 136, 54, 140, 28));
    add(EVERY, "EDIT", "", DIGITS, (l + 284, 54, 54, 26));
    add(NOTE, label, "minutes", plain, (l + 346, 57, 60, 22));
    add(NOTE, label, "Rest for", plain, (l, 93, 136, 22));
    add(LENGTH_BAR, "msctls_trackbar32", "", BAR, (l + 136, 90, 140, 28));
    add(LENGTH, "EDIT", "", DIGITS, (l + 284, 90, 54, 26));
    add(NOTE, label, "seconds", plain, (l + 346, 93, 60, 22));
    add(NOTE, label, "Show it as", plain, (l, 129, 136, 22));
    let first = RADIO | WS_GROUP | WS_TABSTOP;
    add(FULLSCREEN, "BUTTON", "Full screen", first, (l + 142, 127, 110, 24));
    add(POPUP, "BUTTON", "Popup", RADIO, (l + 262, 127, 90, 24));

    let names = ["First line", "Second line", "Reminder 10 s before"];
    for n in 0..6u16 {
        let top = 226 + i32::from(n) * 34 + i32::from(n / 3) * 40;
        let group = if n % 3 == 0 { WS_GROUP } else { 0 };
        add(NOTE, label, names[usize::from(n % 3)], plain | group, (l, top + 3, 136, 22));
        add(WORDS + n, "EDIT", "", EDIT, (l + 142, top, 264, 26));
    }

    add(HOLD, "BUTTON", "Wait while something is fullscreen", CHECK, (r, 54, 396, 24));
    add(PAUSE, "BUTTON", "Pause while I use certain apps", CHECK, (r, 84, 396, 24));
    let tick = "Tick any app you have open. The countdown stops while it is in front.";
    add(NOTE, label, tick, plain, (r + 18, 111, 378, 38));
    add(APPS, "SysListView32", "Apps", LIST, (r + 18, 152, 378, 132));
    let missing = "Not listed? Pick the app or its shortcut.";
    add(NOTE, label, missing, plain, (r + 18, 297, 232, 38));
    add(ADD_APP, "BUTTON", "Add another app\u{2026}", PUSH, (r + 256, 294, 140, 30));

    add(LONG, "BUTTON", "", CHECK, (r, 382, 396, 24));
    add(HOURS, "BUTTON", "", CHECK, (r, 410, 396, 24));
    add(SOUND, "BUTTON", "Play a sound when a break ends", CHECK, (r, 438, 396, 24));
    add(STRICT, "BUTTON", "Strict mode: hide Snooze and Skip", CHECK, (r, 466, 396, 24));
    add(LOGIN, "BUTTON", "Start when I sign in", CHECK, (r, 494, 396, 24));
    add(UPDATES, "BUTTON", "Check for updates once a day", CHECK, (r, 522, 396, 24));

    add(STATUS, label, "", plain, (l, 552, 660, 40));
    add(OPEN_FILE, "BUTTON", "Open settings file", PUSH, (r + 256, 554, 140, 30));

    for (text, x, y) in
        [("Breaks", l, 18), ("Your words", l, 166), ("When to wait", r, 18), ("More", r, 346)]
    {
        let place = (x, y, 380, 28);
        all.push(Control { id: NOTE, class: label, text, style: plain, place, heading: true });
    }
    for (text, y) in [("Short breaks", 200), ("Long breaks", 342)] {
        let place = (l, y, 380, 22);
        all.push(Control { id: NOTE, class: label, text, style: plain, place, heading: false });
    }
    all
}

unsafe fn create_controls(window: HWND) {
    unsafe {
        for c in controls() {
            CreateWindowExW(
                0,
                wide(c.class).as_ptr(),
                wide(c.text).as_ptr(),
                WS_CHILD | WS_VISIBLE | c.style,
                0,
                0,
                0,
                0,
                window,
                usize::from(c.id) as HMENU,
                GetModuleHandleW(null_mut()),
                null_mut(),
            );
        }
        send(window, EVERY_BAR, TBM_SETRANGEMAX, 0, 120);
        send(window, EVERY_BAR, TBM_SETRANGEMIN, 0, 1);
        send(window, EVERY_BAR, TBM_SETPAGESIZE, 0, 5);
        send(window, LENGTH_BAR, TBM_SETRANGEMAX, 0, 300);
        send(window, LENGTH_BAR, TBM_SETRANGEMIN, 0, 5);
        send(window, LENGTH_BAR, TBM_SETPAGESIZE, 0, 10);
        for id in [EVERY, LENGTH] {
            send(window, id, EM_SETLIMITTEXT, 4, 0);
        }
        for n in 0..6 {
            send(window, WORDS + n, EM_SETLIMITTEXT, MESSAGE_LIMIT, 0);
        }
        let style = LVS_EX_CHECKBOXES | LVS_EX_DOUBLEBUFFER | LVS_EX_FULLROWSELECT;
        send(window, APPS, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, style as isize);
        let column: LVCOLUMNW = zeroed();
        send(window, APPS, LVM_INSERTCOLUMNW, 0, &raw const column as isize);
    }
}

/// Sizes the window and its controls for a display scaling.
unsafe fn arrange(window: HWND, dpi: u32, at: Option<RECT>) {
    unsafe {
        let mut old: RECT = zeroed();
        GetWindowRect(window, &mut old);
        let old = at.unwrap_or(old);
        let mut screen: MONITORINFO = zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromRect(&old, MONITOR_DEFAULTTONEAREST), &mut screen);
        let work = screen.rcWork;

        let outer = |scale: u32| {
            let px = |v: i32| (v * scale as i32 + 48) / 96;
            let mut frame = RECT { left: 0, top: 0, right: px(SIZE.0), bottom: px(SIZE.1) };
            AdjustWindowRectExForDpi(&mut frame, FRAME, 0, 0, dpi);
            (frame.right - frame.left, frame.bottom - frame.top)
        };
        // Draw smaller rather than run off a small screen.
        let (w, h) = outer(dpi);
        let scale = form::fitted_dpi(dpi, h, work.bottom - work.top).min(form::fitted_dpi(
            dpi,
            w,
            work.right - work.left,
        ));
        let px = |v: i32| (v * scale as i32 + 48) / 96;
        let (w, h) = outer(scale);
        let x = old.left.min(work.right - w).max(work.left);
        let y = old.top.min(work.bottom - h).max(work.top);
        SetWindowPos(window, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);

        let mut metrics: NONCLIENTMETRICSW = zeroed();
        metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        let size = metrics.cbSize;
        let out = (&raw mut metrics).cast();
        SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, size, out, 0, dpi);
        let font = |size: i32, weight: u32| {
            let mut f = metrics.lfMessageFont;
            (f.lfHeight, f.lfWeight) = (-px(size), weight as i32);
            CreateFontIndirectW(&f)
        };
        let fonts = [font(14, FW_NORMAL), font(19, FW_SEMIBOLD)];

        // Controls were created in this order, so walking the children finds each one.
        let mut child = GetWindow(window, GW_CHILD);
        for c in controls() {
            let (x, y, w, h) = c.place;
            SendMessageW(child, WM_SETFONT, fonts[usize::from(c.heading)] as usize, 1);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(child, null_mut(), px(x), px(y), px(w), px(h), flags);
            child = GetWindow(child, GW_HWNDNEXT);
        }
        send(window, APPS, LVM_SETCOLUMNWIDTH, 0, px(350) as isize);
        with_form(|f| {
            for old in std::mem::replace(&mut f.fonts, fonts) {
                DeleteObject(old);
            }
        });
    }
}

unsafe fn send(window: HWND, id: u16, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { SendDlgItemMessageW(window, id.into(), message, w, l) }
}

fn text_of(window: HWND, id: u16) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: the size given is that of `buffer`.
    let length =
        unsafe { GetDlgItemTextW(window, id.into(), buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..length as usize])
}

/// Leaves equal text alone, so the typing position does not jump.
fn set_text(window: HWND, id: u16, text: &str) {
    if text_of(window, id) != text {
        // SAFETY: the text ends with a zero.
        unsafe { SetDlgItemTextW(window, id.into(), wide(text).as_ptr()) };
    }
}

fn set_ticked(window: HWND, id: u16, on: bool) {
    // SAFETY: `window` belongs to this thread.
    unsafe { CheckDlgButton(window, id.into(), if on { BST_CHECKED } else { BST_UNCHECKED }) };
}

fn is_ticked(window: HWND, id: u16) -> bool {
    // SAFETY: `window` belongs to this thread.
    unsafe { IsDlgButtonChecked(window, id.into()) == BST_CHECKED }
}

fn with_form<R>(f: impl FnOnce(&mut Form) -> R) -> Option<R> {
    FORM.with(|form| {
        let mut form = form.try_borrow_mut().ok()?;
        let filling = FILLING.replace(true);
        let result = form.as_mut().map(f);
        FILLING.set(filling);
        result
    })
}

impl Form {
    /// Shows the file as it is now, including edits made elsewhere.
    fn load(&mut self, window: HWND) {
        self.store.reload();
        self.list_apps(window);
        self.show(window);
    }

    /// Puts the current settings into every control the user is not editing.
    fn show(&mut self, window: HWND) {
        let s = self.store.settings();
        let words = message_texts(s);
        let every = s.break_every.as_secs() / 60;
        let length = s.break_length.as_secs();
        for (id, bar, value) in [(EVERY, EVERY_BAR, every), (LENGTH, LENGTH_BAR, length)] {
            if !self.pending.contains(&id) {
                set_text(window, id, &value.to_string());
                // SAFETY: `window` belongs to this thread. The bar limits the value itself.
                unsafe { send(window, bar, TBM_SETPOS, 1, value as isize) };
            }
        }
        for (id, text) in (WORDS..).zip(words) {
            if !self.pending.contains(&id) {
                set_text(window, id, text);
            }
        }
        set_ticked(window, FULLSCREEN, s.break_style == BreakStyle::Fullscreen);
        set_ticked(window, POPUP, s.break_style == BreakStyle::Popup);
        set_ticked(window, HOLD, s.hold_during_fullscreen);
        set_ticked(window, PAUSE, s.pause_for_apps.enabled);
        set_ticked(window, LONG, s.long_breaks.enabled);
        set_ticked(window, HOURS, s.working_hours.enabled);
        set_ticked(window, SOUND, s.sound);
        set_ticked(window, STRICT, s.strict);
        set_ticked(window, LOGIN, login::enabled());
        set_ticked(window, UPDATES, s.check_for_updates);
        set_text(window, LONG, &form::long_breaks_label(s));
        set_text(window, HOURS, &form::working_hours_label(s));
        for id in [APPS, ADD_APP] {
            // SAFETY: both controls belong to `window`.
            unsafe {
                EnableWindow(GetDlgItem(window, id.into()), s.pause_for_apps.enabled.into());
            }
        }
        let status = match self.store.error() {
            Some(e) => format!("Settings problem: {e}. Fix it in the settings file."),
            None => "Changes are saved as you make them.".into(),
        };
        set_text(window, STATUS, &status);
    }

    fn list_apps(&mut self, window: HWND) {
        let open: Vec<_> = apps::open()
            .iter()
            .filter_map(|p| Some((p.file_name()?.to_str()?.to_string(), apps::title(p))))
            .collect();
        let chosen = &self.store.settings().pause_for_apps.apps;
        let rows = form::app_rows(chosen, &open, title_of_closed);
        if rows == self.rows && !rows.is_empty() {
            return;
        }
        self.rows = rows;
        // SAFETY: the texts outlive the calls, and the list copies them.
        unsafe {
            send(window, APPS, LVM_DELETEALLITEMS, 0, 0);
            for (n, row) in self.rows.iter().enumerate() {
                let mut text = wide(&row.text());
                let mut item: LVITEMW = zeroed();
                item.mask = LVIF_TEXT;
                item.iItem = n as i32;
                item.pszText = text.as_mut_ptr();
                send(window, APPS, LVM_INSERTITEMW, 0, &raw const item as isize);
                // Image 1 is an empty box and image 2 a ticked one.
                item.stateMask = LVIS_STATEIMAGEMASK;
                item.state = if row.ticked { 2 << 12 } else { 1 << 12 };
                send(window, APPS, LVM_SETITEMSTATE, n, &raw const item as isize);
            }
        }
    }

    /// Saves one value and returns whether that worked.
    fn change(&mut self, window: HWND, change: Change) -> bool {
        // A failure is kept by the store and shown in the status line.
        let saved = self.store.change(&change).is_ok();
        if saved {
            // SAFETY: the name ends with a zero. A missing window is checked.
            unsafe {
                let background = FindWindowW(wide(CLASS).as_ptr(), null_mut());
                if !background.is_null() {
                    PostMessageW(background, WM_SETTINGS_CHANGED, 0, 0);
                }
            }
        }
        self.show(window);
        saved
    }

    /// Saves text and numbers. With `finished`, a number that cannot be used is put back.
    fn save_pending(&mut self, window: HWND, finished: bool) {
        let mut problem = None;
        // Boxes stay in `pending` until their own turn, so saving one keeps what is typed in others.
        for id in self.pending.clone() {
            let text = text_of(window, id);
            let change = match id {
                EVERY => form::number(&text, form::EVERY_MINUTES)
                    .map(|n| Change::BreakEvery(Duration::from_secs(n * 60)))
                    .ok_or("Breaks can come every 1 to 240 minutes."),
                LENGTH => form::number(&text, form::LENGTH_SECONDS)
                    .map(|n| Change::BreakLength(Duration::from_secs(n)))
                    .ok_or("Breaks can last 5 to 1800 seconds."),
                _ => {
                    let which = MESSAGES[usize::from(id - WORDS)];
                    Ok(Change::Message(which, form::message(&text)))
                }
            };
            match change {
                // The box stays as typed until it is saved and the user leaves it.
                Ok(change) => {
                    if self.change(window, change) {
                        self.pending.retain(|p| *p != id);
                    }
                    if finished {
                        self.show(window);
                    }
                }
                Err(_) if finished => {
                    self.pending.retain(|p| *p != id);
                    self.show(window);
                }
                Err(text) => problem = Some(text),
            }
        }
        if let Some(text) = problem {
            set_text(window, STATUS, text);
        }
    }

    fn edited(&mut self, window: HWND, id: u16) {
        if !self.pending.contains(&id) {
            self.pending.push(id);
        }
        // SAFETY: `window` belongs to this thread. Setting a timer again restarts it.
        let delay = if let EVERY | LENGTH = id { NUMBER_DELAY } else { SAVE_DELAY };
        unsafe { SetTimer(window, SAVE_TIMER, delay, None) };
    }

    fn clicked(&mut self, window: HWND, id: u16) {
        let on = is_ticked(window, id);
        let change = match id {
            FULLSCREEN => Change::BreakStyle(BreakStyle::Fullscreen),
            POPUP => Change::BreakStyle(BreakStyle::Popup),
            HOLD => Change::HoldDuringFullscreen(on),
            PAUSE => Change::PauseForApps(on),
            LONG => Change::LongBreaks(on),
            HOURS => Change::WorkingHours(on),
            SOUND => Change::Sound(on),
            STRICT => Change::Strict(on),
            UPDATES => Change::CheckForUpdates(on),
            LOGIN => {
                let result = login::set(on);
                self.show(window);
                if let Err(e) = result {
                    let text = format!("Windows did not allow starting at sign-in: {e}");
                    set_text(window, STATUS, &text);
                }
                return;
            }
            _ => return,
        };
        self.change(window, change);
    }

    fn tick_app(&mut self, window: HWND, index: usize, on: bool) {
        let Some(row) = self.rows.get_mut(index) else { return };
        row.ticked = on;
        let chosen = &self.store.settings().pause_for_apps.apps;
        let apps = form::with_app(chosen, &row.file, on);
        self.change(window, Change::Apps(apps));
    }

    fn add_app(&mut self, window: HWND, program: &Path) {
        let Some(file) = program.file_name().and_then(|f| f.to_str()) else { return };
        let chosen = &self.store.settings().pause_for_apps.apps;
        let apps = form::with_app(chosen, file, true);
        self.change(window, Change::Apps(apps));
        self.list_apps(window);
    }
}

fn message_texts(s: &Settings) -> [&str; 6] {
    let m = &s.messages;
    [
        &m.short_title,
        &m.short_text,
        &m.short_reminder,
        &m.long_title,
        &m.long_text,
        &m.long_reminder,
    ]
    .map(String::as_str)
}

/// The name of an app that is not open: Windows knows where many of them are installed.
fn title_of_closed(file: &str) -> String {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file}");
    let mut found = [0u16; 1024];
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut size = size_of_val(&found) as u32;
        // SAFETY: `size` is the size of `found` in bytes, and the key ends with a zero.
        let result = unsafe {
            let out = found.as_mut_ptr().cast();
            let kinds = RRF_RT_REG_SZ;
            RegGetValueW(root, wide(&key).as_ptr(), null_mut(), kinds, null_mut(), out, &mut size)
        };
        if result == ERROR_SUCCESS {
            let length = (size as usize / 2).saturating_sub(1);
            let path = String::from_utf16_lossy(&found[..length]);
            return apps::title(Path::new(path.trim_matches('"')));
        }
    }
    apps::title(Path::new(file))
}

/// Lets the user pick a program. Windows follows shortcuts by itself.
fn pick_program(window: HWND) -> Option<PathBuf> {
    let mut file = [0u16; 1024];
    let filter = wide("Apps and shortcuts\0*.exe;*.lnk\0");
    let title = wide("Choose an app to pause for");
    let start = std::env::var("ProgramData").unwrap_or_default();
    let start = wide(&format!(r"{start}\Microsoft\Windows\Start Menu\Programs"));
    // SAFETY: every pointer outlives the call, and `nMaxFile` is the size of `file`.
    unsafe {
        let mut dialog: OPENFILENAMEW = zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = window;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = file.as_mut_ptr();
        dialog.nMaxFile = file.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        dialog.lpstrInitialDir = start.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let end = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    let program = PathBuf::from(String::from_utf16_lossy(&file[..end]));
    let is_app = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let name = program.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if is_app && !form::is_launcher(name) {
        return Some(program);
    }
    show_message("That shortcut does not lead to an app. Open the app, then tick it in the list.");
    None
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (id, code) = (w as u16, (w >> 16) as u32);
    match message {
        WM_COMMAND if FILLING.get() => {}
        WM_COMMAND => match (id, code) {
            // Esc
            (id, _) if i32::from(id) == IDCANCEL => unsafe {
                SendMessageW(window, WM_CLOSE, 0, 0);
            },
            (ADD_APP, BN_CLICKED) => {
                // No borrow is held here, because the dialog handles messages while open.
                if let Some(program) = pick_program(window) {
                    with_form(|f| f.add_app(window, &program));
                }
            }
            (OPEN_FILE, BN_CLICKED) => {
                if let Some(path) = with_form(|f| f.store.path().to_path_buf()) {
                    open_in_editor(window, &path);
                }
            }
            (EVERY | LENGTH | WORDS..HOLD, EN_CHANGE) => {
                with_form(|f| {
                    if let EVERY | LENGTH = id {
                        let bar = if id == EVERY { EVERY_BAR } else { LENGTH_BAR };
                        if let Ok(value) = text_of(window, id).parse() {
                            unsafe { send(window, bar, TBM_SETPOS, 1, value) };
                        }
                    }
                    f.edited(window, id);
                });
            }
            (EVERY | LENGTH | WORDS..HOLD, EN_KILLFOCUS) => {
                with_form(|f| f.save_pending(window, true));
            }
            (_, BN_CLICKED) => {
                with_form(|f| f.clicked(window, id));
            }
            _ => {}
        },
        WM_HSCROLL if l != 0 => {
            with_form(|f| unsafe {
                let bar = GetDlgCtrlID(l as HWND) as u16;
                let value = SendMessageW(l as HWND, TBM_GETPOS, 0, 0);
                let id = if bar == EVERY_BAR { EVERY } else { LENGTH };
                set_text(window, id, &value.to_string());
                f.edited(window, id);
            });
        }
        WM_NOTIFY if !FILLING.get() => unsafe {
            let header = &*(l as *const NMHDR);
            if header.idFrom == usize::from(APPS) && header.code == LVN_ITEMCHANGED {
                let change = &*(l as *const NMLISTVIEW);
                let image = |state: u32| (state & LVIS_STATEIMAGEMASK) >> 12;
                let (old, new) = (image(change.uOldState), image(change.uNewState));
                if old != new && old != 0 && new != 0 {
                    with_form(|f| f.tick_app(window, change.iItem as usize, new == 2));
                }
            }
        },
        WM_TIMER => {
            unsafe { KillTimer(window, SAVE_TIMER) };
            with_form(|f| f.save_pending(window, false));
        }
        // Coming back to the window: apps may have opened, or the file may have changed.
        WM_ACTIVATE if id != WA_INACTIVE as u16 => {
            with_form(|f| {
                f.load(window);
                f.save_pending(window, false); // retries what could not be saved before
            });
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
        WM_SETFOCUS => {
            // SAFETY: a null or closed control is ignored.
            unsafe { SetFocus(FOCUSED.get()) };
        }
        WM_ACTIVATE => {
            // SAFETY: both calls accept any window.
            unsafe {
                let focused = GetFocus();
                if IsChild(window, focused) != 0 {
                    FOCUSED.set(focused);
                }
            }
            with_form(|f| f.save_pending(window, true));
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
        WM_CTLCOLORSTATIC => unsafe {
            SetTextColor(w as HDC, GetSysColor(COLOR_WINDOWTEXT));
            SetBkColor(w as HDC, GetSysColor(COLOR_WINDOW));
            return GetSysColorBrush(COLOR_WINDOW) as LRESULT;
        },
        WM_DPICHANGED => unsafe { arrange(window, id.into(), Some(*(l as *const RECT))) },
        WM_CLOSE => unsafe {
            with_form(|f| f.save_pending(window, true));
            DestroyWindow(window);
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

fn open_in_editor(window: HWND, path: &Path) {
    // SAFETY: all strings end with a zero.
    let result = unsafe {
        let file = wide(&path.to_string_lossy());
        let (verb, folder) = (null_mut(), null_mut());
        ShellExecuteW(window, verb, file.as_ptr(), null_mut(), folder, SW_SHOWNORMAL)
    };
    // Windows returns 32 or less on failure, such as when nothing opens .toml files.
    if result as usize <= 32 {
        let _ = Command::new("notepad.exe").arg(path).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_stay_inside_and_apart() {
        let all = controls();
        for (n, a) in all.iter().enumerate() {
            let (x, y, w, h) = a.place;
            assert!(x >= 0 && y >= 0 && x + w <= SIZE.0 && y + h <= SIZE.1, "{}", a.text);
            for b in &all[n + 1..] {
                let (bx, by, bw, bh) = b.place;
                let apart = x + w <= bx || bx + bw <= x || y + h <= by || by + bh <= y;
                assert!(apart, "{} {} touches {} {}", a.id, a.text, b.id, b.text);
            }
        }
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = controls().iter().map(|c| c.id).filter(|id| *id != NOTE).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!((ids.len(), count), (24, 24));
    }
}
