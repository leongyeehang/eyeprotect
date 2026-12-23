//! The settings window. Runs in a process of its own, so it only uses memory while open.
//! Each control saves its own value to the settings file and tells the background app.
use super::{
    apps, login, picture, settings_layout::*, settings_paint as paint, settings_path, show_message,
    system, wide, CLASS, LOGO, WM_SETTINGS_CHANGED,
};
use crate::{
    history,
    settings_form::{self as form, AppRow},
    settings_store::SettingsStore,
};
use eyeprotect_core::{
    settings::{BreakStyle, Change, Message, Settings, MESSAGE_LIMIT, PATH_LIMIT},
    shortcut::{Key, Shortcut},
};
// Named because Windows has a `STRICT` too.
use super::settings_layout::STRICT;
use paint::{Look, Shape};
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, transmute, zeroed},
    ops::RangeInclusive,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    ptr::null_mut,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        Com::*, Diagnostics::Debug::MessageBeep, LibraryLoader::GetModuleHandleW, Registry::*,
    },
    UI::{
        Controls::{Dialogs::*, *},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::ShellExecuteW,
        WindowsAndMessaging::*,
    },
};

pub const WINDOW: &str = "eyeprotect-settings";
const SAVE_TIMER: usize = 1;
const SAVE_DELAY: u32 = 500;
/// Numbers wait longer, so that "4" is not used while someone is typing "45".
const NUMBER_DELAY: u32 = 2000;

// `windows-sys` leaves this out.
const TBM_GETPOS: u32 = WM_USER;

const SAVED: &str = "Changes are saved as you make them.";

const MESSAGES: [Message; 8] = [
    Message::ShortTitle,
    Message::ShortText,
    Message::ShortReminder,
    Message::LongTitle,
    Message::LongText,
    Message::LongReminder,
    Message::Blink,
    Message::Posture,
];

/// What a number box accepts, what it changes, and what to say about other numbers.
type NumberBox = (RangeInclusive<u64>, fn(u64) -> Change, &'static str);

fn number_box(id: u16) -> Option<NumberBox> {
    Some(match id {
        EVERY => (
            form::EVERY_MINUTES,
            |n| Change::BreakEvery(Duration::from_secs(n * 60)),
            "Breaks can come every 1 to 240 minutes.",
        ),
        LENGTH => (
            form::LENGTH_SECONDS,
            |n| Change::BreakLength(Duration::from_secs(n)),
            "Breaks can last 5 to 1800 seconds.",
        ),
        SNOOZES => {
            (0..=10, |n| Change::SnoozeLimit(n as u32), "The limit can be 0 to 10. 0 means none.")
        }
        BLINK_EVERY => (1..=120, |n| Change::BlinkEvery(Duration::from_secs(n * 60)), EVERY_NOTE),
        POSTURE_EVERY => {
            (1..=120, |n| Change::PostureEvery(Duration::from_secs(n * 60)), EVERY_NOTE)
        }
        _ => return None,
    })
}
const EVERY_NOTE: &str = "Small notes can come every 1 to 120 minutes.";

fn is_edited(id: u16) -> bool {
    number_box(id).is_some()
        || (WORDS..WORDS + MESSAGES.len() as u16).contains(&id)
        || matches!(id, START_SCRIPT | END_SCRIPT)
}

struct Form {
    store: SettingsStore,
    rows: Vec<AppRow>,
    /// Edited, but not saved yet.
    pending: Vec<u16>,
    /// The user's picture and sound, so that trying another choice does not lose them.
    files: [String; 2],
}

thread_local! {
    static FORM: RefCell<Option<Form>> = const { RefCell::new(None) };
    /// Set while the program itself changes controls, so that is not taken for user input.
    static FILLING: Cell<bool> = const { Cell::new(false) };
    /// The control to go back to when the window comes to the front again.
    static FOCUSED: Cell<HWND> = const { Cell::new(null_mut()) };
    static OPEN_PAGE: Cell<usize> = const { Cell::new(0) };
    /// In the order of the `font` of a control.
    static FONTS: Cell<[HFONT; 4]> = const { Cell::new(paint::NO_FONTS) };
    /// Pixels for 96 units of the layout.
    static SCALE: Cell<i32> = const { Cell::new(96) };
    /// What an ordinary text box does, for the two that record keys.
    static TEXT_BOX: Cell<WNDPROC> = const { Cell::new(None) };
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
        FORM.set(Some(Form { store, rows: vec![], pending: vec![], files: Default::default() }));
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

/// From the units of the layout to pixels.
fn px(v: i32) -> i32 {
    (v * SCALE.get() + 48) / 96
}

/// Shows the controls of one page and hides the others.
unsafe fn turn_to(window: HWND, page: usize) {
    OPEN_PAGE.set(page);
    unsafe {
        let mut child = GetWindow(window, GW_CHILD);
        for c in controls() {
            let used = c.needs == NOTE || is_ticked(window, c.needs);
            let shown = c.page == EVERYWHERE || c.page == page && used;
            // Silently, because Windows would draw the whole page again for each control.
            let show = if shown { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW;
            SetWindowPos(child, null_mut(), 0, 0, 0, 0, show | keep);
            child = GetWindow(child, GW_HWNDNEXT);
        }
        let all = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN;
        RedrawWindow(window, null_mut(), null_mut(), all);
    }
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
        for id in [EVERY, LENGTH, SNOOZES, BLINK_EVERY, POSTURE_EVERY] {
            send(window, id, EM_SETLIMITTEXT, 4, 0);
        }
        for n in 0..MESSAGES.len() as u16 {
            send(window, WORDS + n, EM_SETLIMITTEXT, MESSAGE_LIMIT, 0);
        }
        for id in [START_SCRIPT, END_SCRIPT] {
            send(window, id, EM_SETLIMITTEXT, PATH_LIMIT, 0);
        }
        for id in [PAUSE_KEYS, BREAK_KEYS] {
            let record: WNDPROC = Some(record_keys);
            let own = transmute::<WNDPROC, isize>(record);
            let old = SetWindowLongPtrW(GetDlgItem(window, id.into()), GWLP_WNDPROC, own);
            TEXT_BOX.set(transmute::<isize, WNDPROC>(old));
        }
        for page in PAGES {
            send(window, NAV, LB_ADDSTRING, 0, wide(page).as_ptr() as isize);
        }
        send(window, NAV, LB_SETCURSEL, 0, 0);
        turn_to(window, 0);
        let mut child = GetWindow(window, GW_CHILD);
        for c in controls() {
            SetWindowLongPtrW(child, GWLP_USERDATA, c.font as isize);
            child = GetWindow(child, GW_HWNDNEXT);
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
        SCALE.set(scale as i32);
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
        let fonts = [
            font(14, FW_NORMAL),
            font(22, FW_SEMIBOLD),
            font(14, FW_SEMIBOLD),
            font(12, FW_NORMAL),
        ];
        let old_fonts = FONTS.replace(fonts);

        // Controls were created in this order, so walking the children finds each one.
        let mut child = GetWindow(window, GW_CHILD);
        for c in controls() {
            let (x, y, w, h) = c.place;
            SendMessageW(child, WM_SETFONT, fonts[c.font] as usize, 1);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(child, null_mut(), px(x), px(y), px(w), px(h), flags);
            child = GetWindow(child, GW_HWNDNEXT);
        }
        send(window, APPS, LVM_SETCOLUMNWIDTH, 0, px(464) as isize);
        send(window, NAV, LB_SETITEMHEIGHT, 0, px(40) as isize);
        for bar in [EVERY_BAR, LENGTH_BAR] {
            send(window, bar, TBM_SETTHUMBLENGTH, px(26) as usize, 0);
        }
        for old in old_fonts {
            DeleteObject(old);
        }
        InvalidateRect(window, null_mut(), 1);
    }
}

unsafe fn send(window: HWND, id: u16, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { SendDlgItemMessageW(window, id.into(), message, w, l) }
}

/// Moves a slider and draws all of it again, because its colour changes up to the knob.
unsafe fn move_bar(window: HWND, id: u16, value: isize) {
    unsafe {
        send(window, id, TBM_SETPOS, 1, value);
        InvalidateRect(GetDlgItem(window, id.into()), null_mut(), 1);
    }
}

fn text_of(window: HWND, id: u16) -> String {
    let mut buffer = [0u16; 2 * PATH_LIMIT + 1];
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
        for (file, used) in self.files.iter_mut().zip([&s.background_picture, &s.sound_file]) {
            if !used.is_empty() {
                file.clone_from(used);
            }
        }
        let words = message_texts(s);
        let minutes = |d: Duration| d.as_secs() / 60;
        for (id, bar, value) in [
            (EVERY, Some(EVERY_BAR), minutes(s.break_every)),
            (LENGTH, Some(LENGTH_BAR), s.break_length.as_secs()),
            (SNOOZES, None, s.snooze_limit.into()),
            (BLINK_EVERY, None, minutes(s.blink_reminders.every)),
            (POSTURE_EVERY, None, minutes(s.posture_reminders.every)),
        ] {
            if !self.pending.contains(&id) {
                set_text(window, id, &value.to_string());
                if let Some(bar) = bar {
                    // SAFETY: `window` belongs to this thread. The bar limits the value itself.
                    unsafe { move_bar(window, bar, value as isize) };
                }
            }
        }
        let scripts =
            [(START_SCRIPT, &s.scripts.break_starts[..]), (END_SCRIPT, &s.scripts.break_ends[..])];
        for (id, text) in (WORDS..).zip(words).chain(scripts) {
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
        set_ticked(window, CALLS, s.hold_during_calls);
        set_ticked(window, VIDEOS, s.notice_videos);
        set_ticked(window, QUIET, s.hold_during_do_not_disturb);
        set_ticked(window, EXERCISES, s.long_breaks.exercises);
        set_ticked(window, BLINK, s.blink_reminders.enabled);
        set_ticked(window, POSTURE, s.posture_reminders.enabled);
        set_ticked(window, HISTORY, s.keep_history);
        let (picture, sound) = (!s.background_picture.is_empty(), !s.sound_file.is_empty());
        set_ticked(window, BLUR, !picture);
        set_ticked(window, OWN_PICTURE, picture);
        set_ticked(window, NO_SOUND, !s.sound);
        set_ticked(window, WINDOWS_SOUND, s.sound && !sound);
        set_ticked(window, OWN_SOUND, s.sound && sound);
        set_text(window, PICTURE_NAME, &file_name(&s.background_picture));
        set_text(window, SOUND_NAME, &file_name(&s.sound_file));
        for (id, keys) in [(PAUSE_KEYS, s.shortcuts.pause), (BREAK_KEYS, s.shortcuts.take_break)] {
            set_text(window, id, &keys.map_or("None".into(), |k| k.to_string()));
        }
        let counts = history::last_week(&history::path(self.store.path()));
        for (id, count) in (COUNTS..).zip([counts.taken, counts.skipped, counts.snoozed]) {
            set_text(window, id, &count.to_string());
        }
        set_ticked(window, STRICT, s.strict);
        set_ticked(window, LOGIN, login::enabled());
        set_ticked(window, UPDATES, s.check_for_updates);
        set_text(window, LONG, &form::long_breaks_label(s));
        set_text(window, HOURS, &form::working_hours_label(s));
        for (id, on) in [
            (APPS, s.pause_for_apps.enabled),
            (ADD_APP, s.pause_for_apps.enabled),
            (EXERCISES, s.long_breaks.enabled),
            (PLAY, s.sound),
        ] {
            // SAFETY: the controls belong to `window`.
            unsafe { EnableWindow(GetDlgItem(window, id.into()), on.into()) };
        }
        // The list of apps shows only while it is used.
        let apps = unsafe { GetWindowLongW(GetDlgItem(window, APPS.into()), GWL_STYLE) as u32 };
        let shown = apps & WS_VISIBLE != 0;
        if OPEN_PAGE.get() == 1 && shown != is_ticked(window, PAUSE) {
            // SAFETY: `window` belongs to this thread.
            unsafe { turn_to(window, 1) };
        }
        let status = match self.store.error() {
            Some(e) => format!("Settings problem: {e}. Fix it in the settings file."),
            None => SAVED.into(),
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
                START_SCRIPT => Ok(Change::StartScript(form::message(&text))),
                END_SCRIPT => Ok(Change::EndScript(form::message(&text))),
                _ if number_box(id).is_some() => {
                    let Some((range, change, problem)) = number_box(id) else { continue };
                    form::number(&text, range).map(change).ok_or(problem)
                }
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
        let slow = number_box(id).is_some() || matches!(id, START_SCRIPT | END_SCRIPT);
        let delay = if slow { NUMBER_DELAY } else { SAVE_DELAY };
        // SAFETY: `window` belongs to this thread. Setting a timer again restarts it.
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
            CALLS => Change::HoldDuringCalls(on),
            VIDEOS => Change::NoticeVideos(on),
            QUIET => Change::HoldDuringDoNotDisturb(on),
            EXERCISES => Change::Exercises(on),
            BLINK => Change::BlinkReminders(on),
            POSTURE => Change::PostureReminders(on),
            HISTORY => Change::KeepHistory(on),
            BLUR => Change::BackgroundPicture(String::new()),
            NO_SOUND => Change::Sound(false),
            WINDOWS_SOUND => {
                self.change(window, Change::SoundFile(String::new()));
                Change::Sound(true)
            }
            PLAY => return play(&self.store.settings().sound_file),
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

    /// Whether a radio button for an own file needs no dialog, because there is a file already.
    fn has_file(&mut self, window: HWND, id: u16) -> bool {
        let [picture, sound] = self.files.clone();
        match id {
            OWN_PICTURE if !picture.is_empty() => {
                self.change(window, Change::BackgroundPicture(picture));
                true
            }
            OWN_SOUND if !sound.is_empty() => {
                self.change(window, Change::SoundFile(sound));
                self.change(window, Change::Sound(true));
                true
            }
            _ => false,
        }
    }

    /// Uses a picture or a sound that the user picked.
    fn use_file(&mut self, window: HWND, id: u16, file: &Path) {
        if id == PICK_SOUND {
            self.change(window, Change::SoundFile(file.to_string_lossy().into()));
            self.change(window, Change::Sound(true));
            return;
        }
        match picture::keep(file, self.store.path()) {
            Ok(copy) => {
                let text = copy.to_string_lossy().into();
                if self.change(window, Change::BackgroundPicture(text)) {
                    picture::forget_others(&copy);
                }
            }
            Err(e) => {
                self.show(window);
                set_text(window, STATUS, &format!("That picture could not be used: {e}"));
            }
        }
    }

    fn use_keys(&mut self, window: HWND, id: u16, keys: Option<Shortcut>) {
        let now = self.store.settings().shortcuts;
        let (change, other) = match id {
            PAUSE_KEYS => (Change::PauseShortcut(keys), now.take_break),
            _ => (Change::TakeBreakShortcut(keys), now.pause),
        };
        if keys.is_some() && keys == other {
            set_text(window, STATUS, "The other box already has those keys.");
            return;
        }
        let current = if id == PAUSE_KEYS { now.pause } else { now.take_break };
        if keys.is_some_and(|k| Some(k) != current && !system::is_free(k)) {
            set_text(window, STATUS, "Another app already uses those keys. Try others.");
            return;
        }
        self.change(window, change);
    }

    fn clear_history(&mut self, window: HWND) {
        let result = std::fs::remove_file(history::path(self.store.path()));
        self.show(window);
        match result {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                set_text(window, STATUS, &format!("The history could not be deleted: {e}"));
            }
            _ => set_text(window, STATUS, "History deleted."),
        }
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

fn file_name(path: &str) -> String {
    Path::new(path).file_name().unwrap_or_default().to_string_lossy().into()
}

fn play(file: &str) {
    if file.is_empty() {
        // SAFETY: no preconditions.
        unsafe { MessageBeep(MB_ICONASTERISK) };
    } else if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).args(["--play-sound", file]).spawn();
    }
}

fn message_texts(s: &Settings) -> [&str; 8] {
    let m = &s.messages;
    [
        &m.short_title,
        &m.short_text,
        &m.short_reminder,
        &m.long_title,
        &m.long_text,
        &m.long_reminder,
        &m.blink,
        &m.posture,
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
    let start = std::env::var("ProgramData").unwrap_or_default();
    let start = format!(r"{start}\Microsoft\Windows\Start Menu\Programs");
    let title = "Choose an app to pause for";
    let program = pick_file(window, title, "Apps and shortcuts\0*.exe;*.lnk\0", &start)?;
    let is_app = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let name = program.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if is_app && !form::is_launcher(name) {
        return Some(program);
    }
    show_message("That shortcut does not lead to an app. Open the app, then tick it in the list.");
    None
}

/// Starts in the folder `start`, or where the user was last if it is empty.
fn pick_file(window: HWND, title: &str, filter: &str, start: &str) -> Option<PathBuf> {
    let mut file = [0u16; 1024];
    let (title, filter, folder) = (wide(title), wide(filter), wide(start));
    // SAFETY: every pointer outlives the call, and `nMaxFile` is the size of `file`.
    unsafe {
        let mut dialog: OPENFILENAMEW = zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = window;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = file.as_mut_ptr();
        dialog.nMaxFile = file.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        if !start.is_empty() {
            dialog.lpstrInitialDir = folder.as_ptr();
        }
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let end = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..end])))
}

fn pick_picture_or_sound(window: HWND, id: u16) -> Option<PathBuf> {
    match id {
        PICK_SOUND => pick_file(window, "Choose a sound", "Sounds\0*.wav;*.mp3\0", ""),
        _ => {
            let kinds = "Pictures\0*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.heic;*.tif;*.tiff\0";
            pick_file(window, "Choose a picture", kinds, "")
        }
    }
}

fn confirm(window: HWND, question: &str) -> bool {
    let flags = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2;
    // SAFETY: both strings end with a zero.
    unsafe {
        MessageBoxW(window, wide(question).as_ptr(), wide("eyeprotect").as_ptr(), flags) == IDYES
    }
}

/// A text box that takes a shortcut instead of text.
unsafe extern "system" fn record_keys(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if let WM_KEYDOWN | WM_SYSKEYDOWN = message {
            let held = |key: VIRTUAL_KEY| GetKeyState(key.into()) < 0;
            let key = match w as u16 {
                VK_BACK | VK_DELETE => None,
                // Closes the window, as everywhere.
                VK_F4 if held(VK_MENU) && !held(VK_CONTROL) => {
                    return DefWindowProcW(window, message, w, l);
                }
                k @ (0x30..=0x39 | 0x41..=0x5A) => Some(Key::Letter(char::from(k as u8))),
                k @ VK_F1..=VK_F24 => Some(Key::Function((k - VK_F1 + 1) as u8)),
                _ => return CallWindowProcW(TEXT_BOX.get(), window, message, w, l),
            };
            let keys = key.map(|key| Shortcut {
                ctrl: held(VK_CONTROL),
                alt: held(VK_MENU),
                shift: held(VK_SHIFT),
                win: held(VK_LWIN) || held(VK_RWIN),
                key,
            });
            let parent = GetParent(window);
            let id = GetDlgCtrlID(window) as u16;
            if keys.is_none_or(|k| k.is_safe()) {
                with_form(|f| f.use_keys(parent, id, keys));
            } else {
                set_text(parent, STATUS, "Other apps need those keys. Try two held keys and a letter, such as Ctrl+Alt+P.");
            }
            return 0;
        }
        // Windows would beep for the letters.
        if let WM_CHAR | WM_SYSCHAR = message {
            return 0;
        }
        CallWindowProcW(TEXT_BOX.get(), window, message, w, l)
    }
}

/// Draws one name in the list of pages.
unsafe fn draw_page_name(item: &DRAWITEMSTRUCT) {
    let Some(name) = PAGES.get(item.itemID as usize) else { return };
    let c = paint::palette();
    let chosen = item.itemState & ODS_SELECTED != 0;
    let focused = item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
    let r = item.rcItem;
    let (w, h) = (r.right - r.left, r.bottom - r.top - px(4));
    // SAFETY: drawing on the surface that Windows gave.
    unsafe {
        paint::fill(item.hDC, &r, c.page);
        if chosen {
            let outline = if focused { c.accent } else { c.chosen };
            let all = Shape { x: r.left, y: r.top, w, h, radius: px(5), color: outline };
            let mark = Shape {
                x: r.left + px(3),
                y: r.top + (h - px(16)) / 2,
                w: px(3),
                h: px(16),
                radius: px(3) / 2,
                color: c.accent,
            };
            paint::shapes(item.hDC, c.page, &[all, all.inset(px(2).max(1), c.chosen), mark]);
        }
        let font = FONTS.get()[if chosen { HEADING } else { PLAIN }];
        let area = RECT { left: r.left + px(16), bottom: r.top + h, ..r };
        paint::text(item.hDC, name, font, c.text, area);
    }
}

/// Draws the page behind the controls: cards, the lines between their rows, and text boxes.
unsafe fn draw_page(window: HWND, dc: HDC) {
    let c = paint::palette();
    let (all, cards) = layout();
    let open = |page: usize| page == OPEN_PAGE.get();
    // SAFETY: drawing on the surface that Windows gave.
    unsafe {
        let mut area: RECT = zeroed();
        GetClientRect(window, &mut area);
        paint::fill(dc, &area, c.page);
        for card in cards.iter().filter(|card| open(card.page)) {
            let rows = card.shown(|id| is_ticked(window, id));
            let edge = shape(card.place(&rows), 7, c.line);
            paint::shapes(dc, c.page, &[edge, edge.inset(px(1).max(1), c.card)]);
            let mut y = card.top;
            for row in &rows[..rows.len() - 1] {
                y += row;
                let line = shape(card.place(&rows), 0, c.line).inset(px(1).max(1), c.line);
                let top = px(y);
                let line =
                    RECT { left: line.x, top, right: line.x + line.w, bottom: top + px(1).max(1) };
                paint::fill(dc, &line, c.line);
            }
        }
        let focused = GetFocus();
        for edit in all.iter().filter(|e| e.class == "EDIT" && open(e.page)) {
            let here = GetDlgItem(window, edit.id.into()) == focused;
            let edge = shape(frame_of(edit.place), 4, if here { c.accent } else { c.edge });
            let width = if here { px(2) } else { px(1) };
            paint::shapes(dc, c.card, &[edge, edge.inset(width.max(1), c.card)]);
        }
    }
}

/// The colours of a standard control, and the brush behind it.
unsafe fn colors(dc: HDC, back: u32, text: Option<u32>) -> LRESULT {
    // SAFETY: the surface came from Windows, which also owns the brush.
    unsafe {
        if let Some(text) = text {
            SetTextColor(dc, text);
            SetBkColor(dc, back);
        }
        SetDCBrushColor(dc, back);
        GetStockObject(DC_BRUSH) as LRESULT
    }
}

fn controls() -> Vec<Control> {
    layout().0
}

fn shape((x, y, w, h): (i32, i32, i32, i32), radius: i32, color: u32) -> Shape {
    // Both edges are rounded, not the size, so that neighbours meet.
    let (left, top) = (px(x), px(y));
    Shape { x: left, y: top, w: px(x + w) - left, h: px(y + h) - top, radius: px(radius), color }
}

/// The text box whose frame is at this point of the open page.
fn edit_at(x: i32, y: i32) -> Option<u16> {
    let here = |c: &Control| {
        let s = shape(frame_of(c.place), 0, 0);
        (s.x..s.x + s.w).contains(&x) && (s.y..s.y + s.h).contains(&y)
    };
    let (all, _) = layout();
    let edit = |c: &&Control| c.class == "EDIT" && c.page == OPEN_PAGE.get() && here(c);
    all.iter().find(edit).map(|c| c.id)
}

/// Draws switches, choices and sliders. Returns what Windows should still do itself.
unsafe fn draw_control(draw: &NMCUSTOMDRAW) -> u32 {
    let control = draw.hdr.hwndFrom;
    let id = draw.hdr.idFrom as u16;
    let c = paint::palette();
    let r = draw.rc;
    // SAFETY: the control belongs to this thread, and the surface came from Windows.
    unsafe {
        if let EVERY_BAR | LENGTH_BAR = id {
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let part = Shape { x: r.left, y: r.top, w, h, radius: 0, color: c.edge };
            match (draw.dwDrawStage, draw.dwItemSpec as u32) {
                (CDDS_PREPAINT, _) => return CDRF_NOTIFYITEMDRAW,
                (CDDS_ITEMPREPAINT, TBCD_CHANNEL) => {
                    let h = px(4);
                    let y = part.y + (part.h - h) / 2;
                    let all = Shape { y, h, radius: h / 2, ..part };
                    let mut thumb: RECT = zeroed();
                    SendMessageW(control, TBM_GETTHUMBRECT, 0, &raw mut thumb as LPARAM);
                    let w = (thumb.left + thumb.right) / 2 - part.x;
                    paint::shapes(draw.hdc, c.card, &[all, Shape { w, color: c.accent, ..all }]);
                }
                (CDDS_ITEMPREPAINT, TBCD_THUMB) => {
                    let size = w.min(h);
                    let (x, y) = (part.x + (w - size) / 2, part.y + (h - size) / 2);
                    let radius = size / 2;
                    let knob = Shape { x, y, w: size, h: size, radius, color: c.accent };
                    let mut list = vec![knob];
                    if GetFocus() == control && paint::shows_focus(control) {
                        list.push(knob.inset(px(4), c.on_accent));
                    }
                    paint::shapes(draw.hdc, c.card, &list);
                }
                _ => return CDRF_DODEFAULT,
            }
            return CDRF_SKIPDEFAULT;
        }
        let kind = GetWindowLongW(control, GWL_STYLE) & BS_TYPEMASK;
        if draw.dwDrawStage != CDDS_PREPAINT
            || !matches!(kind, BS_AUTOCHECKBOX | BS_AUTORADIOBUTTON)
        {
            return CDRF_DODEFAULT;
        }
        let look = Look {
            on: SendMessageW(control, BM_GETCHECK, 0, 0) as u32 == BST_CHECKED,
            enabled: IsWindowEnabled(control) != 0,
            focus: GetFocus() == control && paint::shows_focus(control),
        };
        let mut words = [0u16; 256];
        let length = GetWindowTextW(control, words.as_mut_ptr(), words.len() as i32);
        let words = String::from_utf16_lossy(&words[..length as usize]);
        let fonts = FONTS.get();
        if kind == BS_AUTOCHECKBOX {
            paint::switch(draw.hdc, r, &words, &look, (fonts[PLAIN], fonts[SMALL]), px);
        } else {
            paint::choice(draw.hdc, r, &words, &look, fonts[PLAIN], px);
        }
        CDRF_SKIPDEFAULT
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (id, code) = (w as u16, (w >> 16) as u32);
    if message == WM_COMMAND && matches!(code, EN_SETFOCUS | EN_KILLFOCUS) {
        // The frame of a text box shows the focus. Buttons and lists send other codes.
        let edits = controls().into_iter().filter(|c| c.class == "EDIT" && c.id == id);
        for edit in edits {
            let s = shape(frame_of(edit.place), 0, 0);
            let area = RECT { left: s.x, top: s.y, right: s.x + s.w, bottom: s.y + s.h };
            // SAFETY: `window` belongs to this thread.
            unsafe { InvalidateRect(window, &area, 1) };
        }
    }
    match message {
        WM_LBUTTONDOWN => {
            if let Some(id) = edit_at(l as i16 as i32, (l >> 16) as i16 as i32) {
                // SAFETY: the box belongs to `window`.
                unsafe { SetFocus(GetDlgItem(window, id.into())) };
            }
        }
        WM_NOTIFY if unsafe { (*(l as *const NMHDR)).code } == NM_CUSTOMDRAW => {
            // SAFETY: this message always comes with that structure. The list of apps sends a
            // longer one, which starts the same way.
            return unsafe { draw_control(&*(l as *const NMCUSTOMDRAW)) } as LRESULT;
        }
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
            (NAV, LBN_SELCHANGE) => unsafe {
                let page = send(window, NAV, LB_GETCURSEL, 0, 0);
                turn_to(window, page.max(0) as usize);
            },
            // As above, no borrow is held while a dialog is open.
            (PICK_PICTURE | PICK_SOUND | OWN_PICTURE | OWN_SOUND, BN_CLICKED) => {
                let button = match id {
                    OWN_PICTURE => PICK_PICTURE,
                    OWN_SOUND => PICK_SOUND,
                    _ => id,
                };
                if with_form(|f| f.has_file(window, id)) != Some(false) {
                    return 0;
                }
                // Windows clicks an empty radio button whenever it gets the focus, which would
                // open the dialog again after Cancel.
                // SAFETY: the button belongs to `window`.
                unsafe { SetFocus(GetDlgItem(window, button.into())) };
                match pick_picture_or_sound(window, button) {
                    Some(file) => with_form(|f| f.use_file(window, button, &file)),
                    None => with_form(|f| f.show(window)),
                };
            }
            (CLEAR_HISTORY, BN_CLICKED) => {
                if confirm(window, "Delete the history of your breaks?") {
                    with_form(|f| f.clear_history(window));
                }
            }
            (_, EN_CHANGE) if is_edited(id) => {
                with_form(|f| {
                    if let EVERY | LENGTH = id {
                        let bar = if id == EVERY { EVERY_BAR } else { LENGTH_BAR };
                        if let Ok(value) = text_of(window, id).parse() {
                            unsafe { move_bar(window, bar, value) };
                        }
                    }
                    f.edited(window, id);
                });
            }
            (_, EN_KILLFOCUS) if is_edited(id) => {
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
                InvalidateRect(l as HWND, null_mut(), 1);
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
        WM_ERASEBKGND => {
            // SAFETY: the surface came from Windows.
            unsafe { draw_page(window, w as HDC) };
            return 1;
        }
        WM_CTLCOLORLISTBOX => return unsafe { colors(w as HDC, paint::palette().page, None) },
        WM_DRAWITEM => unsafe {
            draw_page_name(&*(l as *const DRAWITEMSTRUCT));
            return 1;
        },
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => unsafe {
            let c = paint::palette();
            let control = l as HWND;
            let id = GetDlgCtrlID(control) as u16;
            let font = GetWindowLongPtrW(control, GWLP_USERDATA) as usize;
            let on_page = matches!(font, TITLE | HEADING) || matches!(id, STATUS | CLEAR_HISTORY);
            let muted = font == SMALL || id == STATUS && text_of(window, STATUS) == SAVED;
            let text = if muted { c.muted } else { c.text };
            return colors(w as HDC, if on_page { c.page } else { c.card }, Some(text));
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
    fn every_page_has_controls_and_words_match_their_boxes() {
        let all = controls();
        for page in 0..PAGES.len() {
            assert!(all.iter().any(|c| c.page == page && c.id != NOTE), "{page}");
        }
        let boxes = all.iter().filter(|c| (WORDS..HOLD).contains(&c.id)).count();
        assert_eq!((boxes, message_texts(&Settings::default()).len()), (8, MESSAGES.len()));
    }
}
