//! The macOS background app: one timer and one menu bar icon.
mod login;
pub mod settings;
mod settings_layout;
mod system;
mod tray;

use crate::{
    app::{App, Request},
    menu::{self, Action, Item},
    platform::System,
    settings_store::SettingsStore,
};
use objc2::{
    declare_class, msg_send_id, mutability::MainThreadOnly, rc::Retained, runtime::AnyObject, sel,
    ClassType, DeclaredClass,
};
use objc2_app_kit::{
    NSAlert, NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuDelegate, NSMenuItem,
    NSWorkspace, NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    MainThreadMarker, NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes, NSString,
    NSTimer,
};
use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    path::PathBuf,
    process::ExitCode,
    time::{Duration, SystemTime},
};
use system::MacSystem;
use tray::Tray;

/// How soon to notice that a break screen has closed.
const BREAK_POLL: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(30);

thread_local! {
    static APP: RefCell<Option<App<MacSystem>>> = const { RefCell::new(None) };
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    /// When the schedule wants to be asked again.
    static DUE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// What the entries of the open menu do.
    static MENU: RefCell<Vec<Item>> = const { RefCell::new(vec![]) };
    /// When the settings file was last changed, as far as the app knows.
    static SAVED: Cell<Option<SystemTime>> = const { Cell::new(None) };
}

declare_class!(
    /// Receives everything that macOS reports.
    pub struct Delegate;

    // SAFETY: NSObject has no rules for subclasses, and this one has no fields or Drop.
    unsafe impl ClassType for Delegate {
        type Super = NSObject;
        type Mutability = MainThreadOnly;
        const NAME: &'static str = "EyeprotectDelegate";
    }

    impl DeclaredClass for Delegate {}

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSMenuDelegate for Delegate {
        #[method(menuNeedsUpdate:)]
        fn menu_needs_update(&self, menu: &NSMenu) {
            self.show_items(menu);
        }
    }

    unsafe impl Delegate {
        #[method(timer:)]
        fn timer(&self, _timer: &NSTimer) {
            timer_fired();
        }

        #[method(woke:)]
        fn woke(&self, _notification: Option<&AnyObject>) {
            with_app(App::check);
        }

        /// The settings window saved something.
        #[method(saved:)]
        fn saved(&self, _notification: Option<&AnyObject>) {
            with_app(App::check);
        }

        #[method(chosen:)]
        fn chosen(&self, item: &NSMenuItem) {
            // SAFETY: called on the main thread.
            let number = usize::try_from(unsafe { item.tag() }).unwrap_or(0);
            let action = MENU.with_borrow(|items| menu::action_at(items, number));
            let request = action.and_then(|action| with_app(|app| app.action(action)));
            carry_out(request);
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Delegate> {
        // SAFETY: plain creation of an object without fields.
        unsafe { msg_send_id![mtm.alloc::<Delegate>(), init] }
    }

    fn show_items(&self, menu: &NSMenu) {
        let items = with_app(|app| {
            app.action(Action::Reload);
            app.check();
            app.menu()
        });
        let Some(mut items) = items else { return };
        // There are no updates on macOS yet.
        items.retain(|i| !matches!(i, Item::Button { action: Action::CheckForUpdates, .. }));
        // SAFETY: called on the main thread.
        unsafe { menu.removeAllItems() };
        tray::fill_menu(MainThreadMarker::from(self), menu, &items, self, &mut 0);
        MENU.set(items);
    }
}

fn folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/eyeprotect"))
}

fn settings_path() -> Option<PathBuf> {
    Some(folder()?.join("settings.toml"))
}

/// Held until the process ends, so that only one copy runs. Nothing if another copy has it.
fn only_copy(folder: &std::path::Path) -> std::io::Result<Option<File>> {
    fs::create_dir_all(folder)?;
    let file = File::create(folder.join("eyeprotect.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

pub fn run(_updated: bool) -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else { return ExitCode::FAILURE };
    let application = NSApplication::sharedApplication(mtm);
    // No Dock icon and no menus of its own.
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let (Some(folder), Some(path)) = (folder(), settings_path()) else {
        show_message("eyeprotect could not find your settings folder (HOME is not set).");
        return ExitCode::FAILURE;
    };
    let _lock = match only_copy(&folder) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            show_message("eyeprotect is already running. Look for the eye icon in the menu bar.");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            show_message(&format!("eyeprotect could not use its settings folder: {e}"));
            return ExitCode::FAILURE;
        }
    };

    let delegate = Delegate::new(mtm);
    // SAFETY: the delegate has this method, and is kept in DELEGATE until the process ends.
    unsafe {
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
            &delegate,
            sel!(woke:),
            Some(NSWorkspaceDidWakeNotification),
            None,
        );
        settings::listen(&delegate, sel!(saved:));
    }
    let tray = Tray::new(mtm, &delegate);
    DELEGATE.set(Some(delegate));
    let store = SettingsStore::open(path);
    SAVED.set(last_saved());
    APP.set(Some(App::new(MacSystem::new(mtm, tray), store)));
    with_app(App::check);
    // SAFETY: called on the main thread. Returns only when the app ends.
    unsafe { application.run() };
    ExitCode::SUCCESS
}

fn timer_fired() {
    // While a break is showing, most rounds only look whether it has closed.
    let waiting = APP.with(|app| {
        let mut app = app.try_borrow_mut().ok()?;
        let system = app.as_mut()?.system_mut();
        Some(system.showing_break() && system.now() < DUE.get())
    });
    if waiting == Some(true) {
        set_timer(BREAK_POLL);
    } else {
        with_app(App::check);
    }
}

/// Runs `f`, then updates the icon and sets the timer for the next check.
fn with_app<R>(f: impl FnOnce(&mut App<MacSystem>) -> R) -> Option<R> {
    APP.with(|cell| {
        // Something else can arrive while one thing is being handled. Try again shortly.
        let Ok(mut slot) = cell.try_borrow_mut() else {
            set_timer(Duration::from_millis(100));
            return None;
        };
        let app = slot.as_mut()?;
        let result = f(app);
        let left = app.warning_left();
        app.refresh_tray(left);
        let mut wait = app.next_check().min(LONGEST_WAIT);
        let system = app.system_mut();
        DUE.set(system.now() + wait);
        if let Some(left) = left {
            wait = wait.min(until_next_second(left));
        }
        if system.showing_break() {
            wait = wait.min(BREAK_POLL);
        }
        set_timer(wait);
        Some(result)
    })
}

/// How long a countdown that rounds up stays the same.
fn until_next_second(left: Duration) -> Duration {
    match left.subsec_nanos() {
        0 => Duration::from_secs(1),
        part => Duration::from_nanos(part.into()),
    }
}

/// Replaces the timer. It also runs while the menu is open.
fn set_timer(wait: Duration) {
    let seconds = wait.max(Duration::from_millis(10)).as_secs_f64();
    let timer = DELEGATE.with_borrow(|delegate| {
        let delegate = delegate.as_ref()?;
        // SAFETY: the delegate has this method and lives as long as the program.
        unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                seconds,
                delegate,
                sel!(timer:),
                None,
                false,
            );
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            Some(timer)
        }
    });
    if let Some(old) = TIMER.replace(timer) {
        // SAFETY: made on this thread.
        unsafe { old.invalidate() };
    }
}

fn last_saved() -> Option<SystemTime> {
    fs::metadata(settings_path()?).ok()?.modified().ok()
}

impl App<MacSystem> {
    /// Collects a closed break screen before anything else, and picks up edits to the settings.
    fn check(&mut self) {
        self.system_mut().tidy();
        settings::tidy();
        if let Some(code) = self.system_mut().take_exit() {
            self.break_exited(code);
        }
        let saved = last_saved();
        if SAVED.replace(saved) != saved {
            self.action(Action::Reload);
        }
        self.tick();
    }

    fn refresh_tray(&mut self, warning_left: Option<Duration>) {
        let resting = self.resting();
        let tip = self.trouble().map_or_else(|| self.status(), String::from);
        let seconds = |left: Duration| left.as_secs() + u64::from(left.subsec_nanos() > 0);
        // Notifications need permission, so a mark beside the icon says that something is wrong.
        let mark = if self.trouble().is_some() { "!" } else { "" };
        let countdown = warning_left.map_or(mark.into(), |left| seconds(left).to_string());
        self.system_mut().tray.update(tip, countdown, resting);
    }
}

fn carry_out(request: Option<Request>) {
    match request {
        Some(Request::OpenSettings) => settings::open(),
        Some(Request::Tell(text)) => show_message(&text),
        Some(Request::Quit) => {
            if let Some(mtm) = MainThreadMarker::new() {
                // SAFETY: called on the main thread.
                unsafe { NSApplication::sharedApplication(mtm).terminate(None) };
            }
        }
        _ => {}
    }
}

fn show_message(text: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    #[allow(deprecated)] // the new way does not come to the front by itself
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    // SAFETY: called on the main thread.
    unsafe {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str("eyeprotect"));
        alert.setInformativeText(&NSString::from_str(text));
        alert.runModal();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_changes_on_whole_seconds() {
        assert_eq!(until_next_second(Duration::from_secs(10)), Duration::from_secs(1));
        assert_eq!(until_next_second(Duration::from_millis(9300)), Duration::from_millis(300));
    }

    #[test]
    fn a_second_copy_is_noticed() {
        let folder = std::env::temp_dir().join(format!("eyeprotect-lock-{}", std::process::id()));
        let first = only_copy(&folder).unwrap();
        assert!(first.is_some());
        assert!(only_copy(&folder).unwrap().is_none());
        drop(first);
        assert!(only_copy(&folder).unwrap().is_some());
        let _ = fs::remove_dir_all(folder);
    }
}
