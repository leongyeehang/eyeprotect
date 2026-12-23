//! Connects the schedule, the settings file and the operating system.
use crate::{
    cli::outcome_from_code,
    menu::{self, Action, Item, MenuView},
    platform::{BreakArgs, System},
    settings_store::SettingsStore,
    update::{Answer, Version},
};
use eyeprotect_core::engine::{BreakKind, Command, Effect, Engine, Inputs, Outcome, State};
use std::{fs, io::Write, path::PathBuf, time::Duration};

/// How long after its planned end a break screen may live before it is killed.
pub const KILL_AFTER: Duration = Duration::from_secs(10);

/// Something only the caller can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    None,
    OpenSettings,
    /// Show this to the user.
    Tell(String),
    CheckForUpdates,
    Update(Version),
    Quit,
}

/// Signing in is busy, and the network may not be there yet.
const FIRST_UPDATE_CHECK: Duration = Duration::from_secs(60);
const NEXT_UPDATE_CHECK: Duration = Duration::from_secs(24 * 3600);
const UPDATE_RETRY: Duration = Duration::from_secs(3600);

const LOG_LIMIT: u64 = 64 * 1024;

pub struct App<S> {
    system: S,
    store: SettingsStore,
    engine: Engine,
    /// Set while a break screen is open: when to give up on it.
    kill_at: Option<Duration>,
    /// The chosen app that is in front, and the name to show for it.
    pausing_app: Option<(PathBuf, String)>,
    /// When to look for a newer version again.
    update_at: Duration,
    update: Option<Version>,
    /// Whether the last notification offered the update.
    offered_update: bool,
}

impl<S: System> App<S> {
    pub fn new(system: S, store: SettingsStore) -> App<S> {
        let engine = Engine::new(store.settings().clone(), system.now());
        let update_at = system.now() + FIRST_UPDATE_CHECK;
        App {
            system,
            store,
            engine,
            kill_at: None,
            pausing_app: None,
            update_at,
            update: None,
            offered_update: false,
        }
    }

    /// Call when `next_check` has passed, and after the computer wakes.
    pub fn tick(&mut self) {
        let inputs = self.inputs();
        if self.kill_at.is_some_and(|at| inputs.now >= at) {
            self.kill_at = None;
            self.log("closed a break screen that did not end on time");
            self.system.kill_break();
            self.command(Command::BreakEnded(Outcome::Completed));
        }
        let effect = self.engine.tick(&inputs);
        self.apply(effect);
        self.look_for_update(&inputs);
    }

    pub fn action(&mut self, a: Action) -> Request {
        match a {
            Action::TakeBreak => self.command(Command::TakeBreakNow),
            Action::Snooze => self.command(Command::Snooze),
            Action::Skip => self.command(Command::Skip),
            Action::PauseHour => self.command(Command::Pause(Some(Duration::from_secs(3600)))),
            Action::PauseUntilResumed => self.command(Command::Pause(None)),
            Action::Resume => self.command(Command::Resume),
            Action::Change(change) => {
                // A failure is kept by the store and shown in the menu.
                if let Ok(settings) = self.store.change(&change) {
                    let settings = settings.clone();
                    self.command(Command::SetSettings(settings.into()));
                }
            }
            Action::Reload => {
                let settings = self.store.reload().clone();
                self.command(Command::SetSettings(settings.into()));
            }
            Action::StartAtLogin(on) => {
                if let Err(e) = self.system.set_start_at_login(on) {
                    let text = "Windows did not allow changing the start at sign-in";
                    return Request::Tell(format!("{text}: {e}"));
                }
            }
            Action::CheckForUpdates => return Request::CheckForUpdates,
            Action::Update(version) => return Request::Update(version),
            Action::OpenSettings => return Request::OpenSettings,
            Action::Quit => {
                if self.kill_at.take().is_some() {
                    self.system.kill_break();
                }
                return Request::Quit;
            }
        }
        Request::None
    }

    pub fn break_exited(&mut self, code: u32) {
        // A break that was killed has already been dealt with.
        if self.kill_at.take().is_none() {
            return;
        }
        let outcome = outcome_from_code(code);
        if outcome.is_none() {
            self.log(&format!("the break screen failed with code {code}"));
        }
        if outcome == Some(Outcome::Completed) && self.store.settings().sound {
            self.system.play_sound();
        }
        self.command(Command::BreakEnded(outcome.unwrap_or(Outcome::Completed)));
    }

    /// The helper that looked for a newer version has closed.
    pub fn update_checked(&mut self, answer: Answer) {
        match answer {
            Answer::Newest => {}
            Answer::Failed => self.update_at = self.system.now() + UPDATE_RETRY,
            Answer::Newer(version) if version > Version::current() => {
                self.update = Some(version);
                let text = format!("Version {version} is available. Click here to update.");
                self.system.warn(&text);
                self.offered_update = true;
            }
            Answer::Newer(_) => {}
        }
    }

    /// The user clicked the last notification.
    pub fn notification_clicked(&mut self) -> Request {
        match self.update {
            Some(version) if self.offered_update => Request::Update(version),
            _ => Request::None,
        }
    }

    pub fn menu(&self) -> Vec<Item> {
        menu::build(&MenuView {
            state: self.engine.state(),
            until_break: self.engine.until_break(),
            settings: self.store.settings(),
            error: self.store.error(),
            app: self.app_name(),
            starts_at_login: self.system.starts_at_login(),
            update: self.update,
        })
    }

    /// One line for the tray tooltip.
    pub fn status(&self) -> String {
        menu::status(self.engine.state(), self.engine.until_break(), self.app_name())
    }

    /// Whether breaks are currently not being counted down.
    pub fn resting(&self) -> bool {
        matches!(
            self.engine.state(),
            State::Held | State::Away | State::AppPaused | State::Paused { .. } | State::OffHours
        )
    }

    pub fn next_check(&self) -> Duration {
        let kill = self.kill_at.map(|at| at.saturating_sub(self.system.now()));
        self.engine.next_check().min(kill.unwrap_or(Duration::MAX))
    }

    /// For the platform code that owns this app.
    pub fn system_mut(&mut self) -> &mut S {
        &mut self.system
    }

    fn app_name(&self) -> Option<&str> {
        self.pausing_app.as_ref().map(|(_, name)| name.as_str())
    }

    /// Looks up the app in front, but only if the user chose any apps.
    fn check_front_app(&mut self) {
        let chosen = &self.store.settings().pause_for_apps;
        if !chosen.enabled || chosen.apps.is_empty() {
            self.pausing_app = None;
            return;
        }
        let is_chosen = |program: &PathBuf| {
            let name = program.file_name().unwrap_or_default();
            chosen.apps.iter().any(|app| name.eq_ignore_ascii_case(app))
        };
        let Some(front) = self.system.front_app() else { return };
        let front = Some(front).filter(is_chosen);
        if front.as_ref() != self.pausing_app.as_ref().map(|(program, _)| program) {
            self.pausing_app = front.map(|program| {
                let name = self.system.app_title(&program);
                (program, name)
            });
        }
    }

    fn inputs(&mut self) -> Inputs {
        self.check_front_app();
        Inputs {
            pause_app: self.pausing_app.is_some(),
            now: self.system.now(),
            idle: self.system.idle(),
            fullscreen: self.system.fullscreen(),
            local: self.system.local_time(),
        }
    }

    /// Only when a notification would not get in the way.
    fn look_for_update(&mut self, inputs: &Inputs) {
        let busy = inputs.fullscreen || inputs.pause_app || self.kill_at.is_some();
        if self.store.settings().check_for_updates && !busy && inputs.now >= self.update_at {
            let started = self.system.check_for_update().is_ok();
            self.update_at = inputs.now + if started { NEXT_UPDATE_CHECK } else { UPDATE_RETRY };
        }
    }

    fn command(&mut self, c: Command) {
        let inputs = self.inputs();
        let effect = self.engine.command(c, &inputs);
        self.apply(effect);
    }

    fn apply(&mut self, effect: Option<Effect>) {
        match effect {
            Some(Effect::Warn { kind }) => {
                let words = &self.store.settings().messages;
                let text = match kind {
                    BreakKind::Short => &words.short_reminder,
                    BreakKind::Long => &words.long_reminder,
                };
                if !text.is_empty() {
                    self.system.warn(text);
                    self.offered_update = false;
                }
            }
            Some(Effect::StartBreak { kind, length, strict }) => {
                let settings = self.store.settings();
                let words = &settings.messages;
                let (title, text) = match kind {
                    BreakKind::Short => (words.short_title.clone(), words.short_text.clone()),
                    BreakKind::Long => (words.long_title.clone(), words.long_text.clone()),
                };
                let style = settings.break_style;
                let args = BreakArgs { length, kind, strict, style, title, text };
                match self.system.start_break(&args) {
                    Ok(()) => self.kill_at = Some(self.system.now() + length + KILL_AFTER),
                    Err(e) => {
                        self.log(&format!("could not start the break screen: {e}"));
                        self.command(Command::BreakEnded(Outcome::Completed));
                    }
                }
            }
            None => {}
        }
    }

    /// Failures here are ignored: there is nowhere left to report them.
    fn log(&self, message: &str) {
        let path = self.store.path().with_file_name("eyeprotect.log");
        let full = fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT);
        let mut options = fs::OpenOptions::new();
        let options = if full { options.write(true).truncate(true) } else { options.append(true) };
        let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
        if let Ok(mut file) = options.create(true).open(path) {
            let _ = writeln!(file, "{time} {message}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{platform::BreakArgs, settings_store::tests::TempDir};
    use eyeprotect_core::{
        engine::BreakKind,
        hours::LocalTime,
        settings::{BreakStyle, Change},
    };
    use std::{
        cell::{Cell, RefCell},
        io,
        path::{Path, PathBuf},
        rc::Rc,
    };

    #[derive(Default)]
    struct Fake {
        now: Duration,
        fullscreen: bool,
        front: &'static str,
        front_checks: Cell<u32>,
        warnings: Vec<String>,
        sounds: u32,
        kills: u32,
        breaks: Vec<BreakArgs>,
        refuse_breaks: bool,
        starts_at_login: bool,
        refuse_login: bool,
        update_checks: u32,
    }
    struct FakeSystem(Rc<RefCell<Fake>>);

    impl System for FakeSystem {
        fn now(&self) -> Duration {
            self.0.borrow().now
        }
        fn idle(&self) -> Duration {
            Duration::ZERO
        }
        fn fullscreen(&self) -> bool {
            self.0.borrow().fullscreen
        }
        fn local_time(&self) -> LocalTime {
            LocalTime { weekday: 0, minute: 600 }
        }
        fn front_app(&self) -> Option<PathBuf> {
            let fake = self.0.borrow();
            fake.front_checks.set(fake.front_checks.get() + 1);
            (!fake.front.is_empty()).then(|| PathBuf::from("apps").join(fake.front))
        }
        fn app_title(&self, program: &Path) -> String {
            format!("The {}", program.file_stem().unwrap().to_string_lossy())
        }
        fn warn(&mut self, text: &str) {
            self.0.borrow_mut().warnings.push(text.into());
        }
        fn play_sound(&mut self) {
            self.0.borrow_mut().sounds += 1;
        }
        fn start_break(&mut self, args: &BreakArgs) -> io::Result<()> {
            let mut fake = self.0.borrow_mut();
            if fake.refuse_breaks {
                return Err(io::Error::other("no"));
            }
            fake.breaks.push(args.clone());
            Ok(())
        }
        fn kill_break(&mut self) {
            self.0.borrow_mut().kills += 1;
        }
        fn starts_at_login(&self) -> bool {
            self.0.borrow().starts_at_login
        }
        fn check_for_update(&mut self) -> io::Result<()> {
            self.0.borrow_mut().update_checks += 1;
            Ok(())
        }
        fn set_start_at_login(&mut self, on: bool) -> io::Result<()> {
            let mut fake = self.0.borrow_mut();
            if fake.refuse_login {
                return Err(io::Error::other("no"));
            }
            fake.starts_at_login = on;
            Ok(())
        }
    }

    struct Rig {
        app: App<FakeSystem>,
        fake: Rc<RefCell<Fake>>,
        dir: TempDir,
    }
    impl Rig {
        fn new(settings: &str) -> Rig {
            let dir = TempDir::new();
            dir.write(settings);
            let fake = Rc::new(RefCell::new(Fake::default()));
            let app = App::new(FakeSystem(fake.clone()), SettingsStore::open(dir.file()));
            Rig { app, fake, dir }
        }
        /// Sleeps exactly as long as the app asks, like the real message loop.
        fn run(&mut self, seconds: u64) {
            let end = self.fake.borrow().now + Duration::from_secs(seconds);
            loop {
                let now = self.fake.borrow().now;
                if now >= end {
                    break;
                }
                let wait = self.app.next_check().max(Duration::from_millis(10));
                self.fake.borrow_mut().now = (now + wait).min(end);
                self.app.tick();
            }
        }
        fn breaks(&self) -> usize {
            self.fake.borrow().breaks.len()
        }
    }
    const MIN: u64 = 60;

    #[test]
    fn break_uses_child_and_its_answer() {
        let mut r = Rig::new("");
        r.run(20 * MIN - 1);
        assert_eq!(r.fake.borrow().warnings, ["Eye break in 10 seconds"]);
        assert_eq!(r.breaks(), 0);
        r.run(1);
        let expected = BreakArgs {
            length: Duration::from_secs(20),
            kind: BreakKind::Short,
            strict: false,
            style: BreakStyle::Fullscreen,
            title: "Look at something 20 feet (6\u{a0}m) away".into(),
            text: "Blink slowly".into(),
        };
        assert_eq!(r.fake.borrow().breaks, [expected]);
        r.app.break_exited(11);
        r.run(5 * MIN);
        assert_eq!(r.breaks(), 2);
        r.app.break_exited(101);
        assert_eq!(r.app.status(), "Next break in 20 min");
    }

    #[test]
    fn stuck_break_is_killed_once() {
        let mut r = Rig::new("");
        r.run(20 * MIN + 29);
        assert_eq!(r.fake.borrow().kills, 0);
        r.run(1);
        assert_eq!(r.fake.borrow().kills, 1);
        assert_eq!(r.app.status(), "Next break in 20 min");
        r.run(5 * MIN);
        r.app.break_exited(1);
        assert_eq!(r.fake.borrow().kills, 1);
        assert_eq!(r.app.status(), "Next break in 15 min", "a late exit changes nothing");
    }

    #[test]
    fn failed_start_does_not_stick() {
        let mut r = Rig::new("");
        r.fake.borrow_mut().refuse_breaks = true;
        r.run(20 * MIN);
        assert_eq!(r.app.status(), "Next break in 20 min");
        let log = std::fs::read_to_string(r.dir.file().with_file_name("eyeprotect.log")).unwrap();
        assert!(log.contains("could not start the break"), "{log}");
    }

    #[test]
    fn picking_a_frequency_saves_and_applies() {
        let mut r = Rig::new("");
        r.run(15 * MIN);
        r.app.action(Action::Change(Change::BreakEvery(Duration::from_secs(30 * MIN))));
        assert!(r.dir.read().contains("break_every_minutes = 30"));
        assert_eq!(r.app.status(), "Next break in 15 min");
        r.app.action(Action::Change(Change::BreakEvery(Duration::from_secs(10 * MIN))));
        assert_eq!(r.fake.borrow().warnings.len(), 1);
    }

    #[test]
    fn picking_popup_applies_to_the_next_break() {
        let mut r = Rig::new("");
        r.app.action(Action::Change(Change::BreakStyle(BreakStyle::Popup)));
        r.app.action(Action::TakeBreak);
        assert_eq!(r.fake.borrow().breaks[0].style, BreakStyle::Popup);
    }

    #[test]
    fn broken_settings_show_in_the_menu() {
        let mut r = Rig::new("");
        r.dir.write("strict = maybe");
        r.app.action(Action::Reload);
        assert!(matches!(&r.app.menu()[0], Item::Label(t) if t.starts_with("Settings problem: ")));
        r.dir.write("break_every_minutes = 30");
        r.app.action(Action::Reload);
        assert_eq!(r.app.status(), "Next break in 30 min");
        assert_eq!(r.app.menu()[0], Item::Label("Next break in 30 min".into()));
    }

    #[test]
    fn sound_plays_only_for_completed_breaks_when_enabled() {
        for (settings, code, sounds) in
            [("sound = true", 0, 1), ("sound = true", 10, 0), ("sound = true", 101, 0), ("", 0, 0)]
        {
            let mut r = Rig::new(settings);
            r.app.action(Action::TakeBreak);
            r.app.break_exited(code);
            assert_eq!(r.fake.borrow().sounds, sounds, "{settings} {code}");
        }
    }

    #[test]
    fn pause_and_open() {
        let mut r = Rig::new("");
        r.app.action(Action::PauseHour);
        assert!(r.app.resting());
        r.run(60 * MIN);
        assert_eq!(r.app.status(), "Next break in 20 min");
        r.app.action(Action::PauseUntilResumed);
        r.run(300 * MIN);
        assert_eq!(r.app.status(), "Paused");
        r.app.action(Action::Resume);
        assert!(!r.app.resting());
        assert_eq!(r.app.action(Action::OpenSettings), Request::OpenSettings);
    }

    #[test]
    fn held_break_can_be_skipped() {
        let mut r = Rig::new("");
        r.fake.borrow_mut().fullscreen = true;
        r.run(25 * MIN);
        assert_eq!((r.app.status().as_str(), r.app.resting()), ("Held: fullscreen app", true));
        r.app.action(Action::Skip);
        assert_eq!(r.app.status(), "Next break in 20 min");
    }

    #[test]
    fn own_words_are_used() {
        let mut r = Rig::new(
            "[messages]\nshort_reminder = 'Soon'\nlong_reminder = 'Big one soon'\n\
             long_title = 'Walk'\nlong_text = ''\n\
             [long_breaks]\nenabled = true\nafter_minutes = 40",
        );
        r.run(20 * MIN);
        r.app.break_exited(0);
        r.run(20 * MIN);
        let fake = r.fake.borrow();
        assert_eq!(fake.warnings, ["Soon", "Big one soon"]);
        assert_eq!((fake.breaks[1].title.as_str(), fake.breaks[1].text.as_str()), ("Walk", ""));
    }

    #[test]
    fn empty_reminder_is_not_shown() {
        let mut r = Rig::new("[messages]\nshort_reminder = ''");
        r.run(20 * MIN);
        assert_eq!((r.fake.borrow().warnings.len(), r.breaks()), (0, 1));
    }

    const ZOOM: &str = "[pause_for_apps]\nenabled = true\napps = ['zoom.EXE']";

    #[test]
    fn chosen_app_in_front_pauses_and_is_named() {
        let mut r = Rig::new(ZOOM);
        r.run(5 * MIN);
        r.fake.borrow_mut().front = "Zoom.exe";
        r.run(60 * MIN);
        assert_eq!((r.app.status().as_str(), r.app.resting()), ("Paused: The Zoom", true));
        assert_eq!(r.breaks(), 0);
        r.fake.borrow_mut().front = "notes.exe";
        r.run(MIN);
        assert!(r.app.status().starts_with("Next break in 1"), "{}", r.app.status());
    }

    #[test]
    fn the_tray_menu_does_not_end_an_app_pause() {
        let mut r = Rig::new(ZOOM);
        r.run(19 * MIN);
        r.fake.borrow_mut().front = "Zoom.exe";
        r.run(MIN);
        r.fake.borrow_mut().front = ""; // the taskbar or our own menu
        r.run(5 * MIN);
        assert_eq!((r.app.status().as_str(), r.breaks()), ("Paused: The Zoom", 0));
        r.fake.borrow_mut().front = "notes.exe";
        r.run(2 * MIN);
        assert_eq!(r.breaks(), 1);
    }

    #[test]
    fn chosen_app_is_noticed_right_before_the_break() {
        let mut r = Rig::new(ZOOM);
        r.run(20 * MIN - 1);
        r.fake.borrow_mut().front = "Zoom.exe";
        r.run(5 * MIN);
        assert_eq!(r.breaks(), 0);
    }

    #[test]
    fn front_app_is_not_looked_up_when_unused() {
        for settings in [
            "[pause_for_apps]\nenabled = false\napps = ['zoom.exe']",
            "[pause_for_apps]\nenabled = true\napps = []",
        ] {
            let mut r = Rig::new(settings);
            r.fake.borrow_mut().front = "zoom.exe";
            r.run(20 * MIN);
            assert_eq!((r.fake.borrow().front_checks.get(), r.breaks()), (0, 1));
        }
    }

    #[test]
    fn start_at_login_can_be_switched_and_reports_failure() {
        let mut r = Rig::new("");
        assert_eq!(r.app.action(Action::StartAtLogin(true)), Request::None);
        assert!(r.fake.borrow().starts_at_login);
        assert_eq!(r.app.action(Action::StartAtLogin(false)), Request::None);
        assert!(!r.fake.borrow().starts_at_login);
        r.fake.borrow_mut().refuse_login = true;
        let answer = r.app.action(Action::StartAtLogin(true));
        assert!(matches!(&answer, Request::Tell(t) if t.contains("no")), "{answer:?}");
    }

    const HOUR: u64 = 60 * MIN;

    #[test]
    fn looks_for_updates_soon_after_starting_and_then_daily() {
        let mut r = Rig::new("");
        let checks = |r: &Rig| r.fake.borrow().update_checks;
        r.run(59);
        assert_eq!(checks(&r), 0);
        r.run(3 * MIN);
        assert_eq!(checks(&r), 1);
        r.app.update_checked(Answer::Newest);
        r.run(23 * HOUR);
        assert_eq!(checks(&r), 1);
        r.run(2 * HOUR);
        assert_eq!(checks(&r), 2);
        r.app.update_checked(Answer::Failed);
        r.run(2 * HOUR);
        assert_eq!(checks(&r), 3, "tries again sooner after a failure");
    }

    #[test]
    fn never_looks_for_updates_by_itself_when_turned_off() {
        let mut r = Rig::new("check_for_updates = false");
        r.run(50 * HOUR);
        assert_eq!(r.fake.borrow().update_checks, 0);
        assert_eq!(r.app.action(Action::CheckForUpdates), Request::CheckForUpdates);
    }

    #[test]
    fn does_not_look_for_updates_while_something_is_fullscreen() {
        let mut r = Rig::new("");
        r.fake.borrow_mut().fullscreen = true;
        r.run(5 * HOUR);
        assert_eq!(r.fake.borrow().update_checks, 0);
        r.fake.borrow_mut().fullscreen = false;
        r.run(10 * MIN);
        assert_eq!(r.fake.borrow().update_checks, 1);
    }

    #[test]
    fn an_update_is_offered_and_one_click_takes_it() {
        let mut r = Rig::new("");
        let newer = Version::parse("9.0.1").unwrap();
        r.app.update_checked(Answer::Newer(newer));
        let shown = r.fake.borrow().warnings.clone();
        assert_eq!(shown, ["Version 9.0.1 is available. Click here to update."]);
        assert_eq!(r.app.notification_clicked(), Request::Update(newer));
        assert!(r
            .app
            .menu()
            .iter()
            .any(|i| matches!(i, Item::Button { action, .. } if *action == Action::Update(newer))));
        assert_eq!(r.app.action(Action::Update(newer)), Request::Update(newer));
    }

    #[test]
    fn clicking_a_break_reminder_does_not_update() {
        let mut r = Rig::new("");
        assert_eq!(r.app.notification_clicked(), Request::None);
        r.app.update_checked(Answer::Newer(Version::parse("9.0.1").unwrap()));
        r.run(20 * MIN - 1);
        assert_eq!(r.fake.borrow().warnings.last().unwrap(), "Eye break in 10 seconds");
        assert_eq!(r.app.notification_clicked(), Request::None);
    }

    #[test]
    fn an_older_version_is_not_offered() {
        let mut r = Rig::new("");
        for old in ["0.0.1", env!("CARGO_PKG_VERSION")] {
            r.app.update_checked(Answer::Newer(Version::parse(old).unwrap()));
        }
        assert!(r.fake.borrow().warnings.is_empty());
    }

    #[test]
    fn quit_kills_an_open_break() {
        let mut r = Rig::new("");
        assert_eq!(r.app.action(Action::Quit), Request::Quit);
        assert_eq!(r.fake.borrow().kills, 0);
        r.app.action(Action::TakeBreak);
        assert_eq!(r.app.action(Action::Quit), Request::Quit);
        assert_eq!(r.fake.borrow().kills, 1);
    }
}
