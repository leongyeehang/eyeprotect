//! Connects the schedule, the settings file and the operating system.
use crate::{
    cli::outcome_from_code,
    control::{self, Control},
    history,
    menu::{self, Action, Item, MenuView},
    platform::{BreakArgs, System},
    settings_store::SettingsStore,
    update::{Answer, Version},
};
use eyeprotect_core::{
    engine::{BreakKind, Command, Effect, Engine, Inputs, Nudge, Outcome, State, AWAY_AFTER},
    settings::{BreakStyle, Shortcuts},
};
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

/// Long enough to follow one slow blink.
const BLINK_NOTE: Duration = Duration::from_secs(6);
/// Rarer than the blink note, and moving takes longer than blinking.
const POSTURE_NOTE: Duration = Duration::from_secs(10);

const LOG_LIMIT: u64 = 64 * 1024;

/// Once can be chance.
const FAILURES_TO_TELL: u32 = 2;
const NOT_OPENING: &str = "The break screen does not open. Quit eyeprotect and install it again";

pub struct App<S> {
    system: S,
    store: SettingsStore,
    engine: Engine,
    /// Set while a break screen is open: when to give up on it.
    kill_at: Option<Duration>,
    /// How many break screens in a row did not open, or crashed.
    failures: u32,
    /// The chosen app that is in front, and the name to show for it.
    pausing_app: Option<(PathBuf, String)>,
    /// When to look for a newer version again.
    update_at: Duration,
    update: Option<Version>,
    /// Whether the last notification offered the update.
    offered_update: bool,
    /// The app whose call holds a break, and what to say about it.
    calling_app: Option<(PathBuf, String)>,
    /// Do Not Disturb is what holds breaks now.
    quiet: bool,
    /// Whether someone who touches nothing turned out to be there, and when that was asked.
    /// Nothing while they use the computer.
    seen: Option<(bool, Duration)>,
    /// The keys in use, and what is wrong with them.
    shortcuts: Shortcuts,
    shortcut_problem: Option<String>,
    /// History that could not be saved, because another app has the file open.
    unwritten: String,
}

/// How long to believe that someone is still watching or listening.
const LOOK_AGAIN: Duration = Duration::from_secs(5 * 60);

impl<S: System> App<S> {
    pub fn new(system: S, store: SettingsStore) -> App<S> {
        let engine = Engine::new(store.settings().clone(), system.now());
        let update_at = system.now() + FIRST_UPDATE_CHECK;
        let mut app = App {
            system,
            store,
            engine,
            kill_at: None,
            failures: 0,
            pausing_app: None,
            update_at,
            update: None,
            offered_update: false,
            calling_app: None,
            quiet: false,
            seen: None,
            shortcuts: Shortcuts::default(),
            shortcut_problem: None,
            unwritten: String::new(),
        };
        app.use_shortcuts();
        app
    }

    /// Call when `next_check` has passed, and after the computer wakes.
    pub fn tick(&mut self) {
        let inputs = self.inputs();
        if self.kill_at.is_some_and(|at| inputs.now >= at) {
            self.kill_at = None;
            self.log("closed a break screen that did not end on time");
            self.system.kill_break();
            self.break_over(Outcome::Completed);
            self.command(Command::BreakEnded(Outcome::Completed));
        }
        let effect = self.engine.tick(&inputs);
        self.apply(effect);
        self.look_for_update(&inputs);
    }

    pub fn action(&mut self, a: Action) -> Request {
        match a {
            Action::TakeBreak => self.command(Command::TakeBreakNow),
            Action::Snooze => self.dismiss(Command::Snooze, Outcome::Snoozed),
            Action::Skip => self.dismiss(Command::Skip, Outcome::Skipped),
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
                self.use_shortcuts();
                self.command(Command::SetSettings(settings.into()));
            }
            Action::StartAtLogin(on) => {
                if let Err(e) = self.system.set_start_at_login(on) {
                    let text = "Could not change the start at sign-in";
                    return Request::Tell(format!("{text}: {e}"));
                }
            }
            Action::CheckForUpdates => return Request::CheckForUpdates,
            Action::Update(version) => return Request::Update(version),
            Action::OpenSettings => return Request::OpenSettings,
            Action::Quit => {
                if self.kill_at.take().is_some() {
                    self.system.kill_break();
                    self.break_over(Outcome::Skipped);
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
            self.break_failed(&format!("the break screen failed with code {code}"));
        } else {
            self.failures = 0;
        }
        let settings = self.store.settings();
        if outcome == Some(Outcome::Completed) && settings.sound {
            self.system.play_sound(&settings.sound_file);
        }
        let outcome = outcome.unwrap_or(Outcome::Completed);
        self.break_over(outcome);
        self.command(Command::BreakEnded(outcome));
    }

    /// Without this, breaks that never appear look like an app that has closed.
    fn break_failed(&mut self, message: &str) {
        self.log(message);
        self.failures = self.failures.saturating_add(1);
        if self.failures == FAILURES_TO_TELL {
            self.system.warn(NOT_OPENING);
            self.offered_update = false;
        }
    }

    /// What to tell the user if breaks do not appear.
    pub fn trouble(&self) -> Option<&'static str> {
        (self.failures >= FAILURES_TO_TELL).then_some(NOT_OPENING)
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

    /// The pause shortcut works both ways, and says so because nothing else on screen changes.
    pub fn pause_pressed(&mut self) {
        if self.engine.is_paused() {
            self.command(Command::Resume);
            self.system.warn("Breaks are on again");
        } else {
            self.command(Command::Pause(None));
            self.system.warn("Breaks are paused. Press the same keys to turn them on again.");
        }
        self.offered_update = false;
    }

    /// Carries out a command from a terminal. The answer is for `control::answer_text`.
    pub fn control(&mut self, c: Control) -> (isize, Request) {
        let request = match c {
            Control::Status => Request::None,
            Control::Break => self.action(Action::TakeBreak),
            Control::Pause(minutes) => {
                let length = minutes.map(|m| Duration::from_secs(u64::from(m) * 60));
                self.command(Command::Pause(length));
                Request::None
            }
            Control::Resume => self.action(Action::Resume),
            Control::Snooze => self.action(Action::Snooze),
            Control::Skip => self.action(Action::Skip),
            Control::Quit => self.action(Action::Quit),
        };
        (control::answer(self.engine.state(), self.engine.until_break()), request)
    }

    /// Snoozes or skips a break that is due but not on screen yet.
    fn dismiss(&mut self, command: Command, outcome: Outcome) {
        let due =
            |state| matches!(state, State::Warning { .. } | State::Held | State::Cooldown { .. });
        let (before, kind) = (self.engine.state(), self.engine.due_kind());
        self.command(command);
        if due(before) && !due(self.engine.state()) {
            self.remember(kind, outcome);
        }
    }

    fn remember(&mut self, kind: BreakKind, outcome: Outcome) {
        if self.store.settings().keep_history {
            self.unwritten += &history::line(kind, outcome);
            match history::add(&history::path(self.store.path()), &self.unwritten) {
                Ok(()) => self.unwritten.clear(),
                Err(e) => self.log(&format!("could not write the history yet: {e}")),
            }
        }
    }

    /// For every way that a break on screen can end, before the engine hears about it.
    fn break_over(&mut self, outcome: Outcome) {
        if let State::Break { kind } = self.engine.state() {
            self.remember(kind, outcome);
        }
        let line = self.store.settings().scripts.break_ends.clone();
        self.script(&line, &[("EYEPROTECT_RESULT", history::outcome_word(outcome))]);
    }

    fn script(&mut self, line: &str, about: &[(&str, &str)]) {
        if !line.is_empty() {
            if let Err(e) = self.system.run_script(line, about) {
                self.log(&format!("could not run {line}: {e}"));
            }
        }
    }

    fn use_shortcuts(&mut self) {
        let wanted = self.store.settings().shortcuts;
        // The app that had the keys may have closed.
        if wanted != self.shortcuts || self.shortcut_problem.is_some() {
            let refused = self.system.set_shortcuts(&wanted);
            self.shortcuts = wanted;
            self.shortcut_problem =
                refused.first().map(|keys| format!("another app already uses {keys}"));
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
            trouble: self.trouble(),
            error: self.store.error().or(self.shortcut_problem.as_deref()),
            can_snooze: self.engine.can_snooze(),
            reason: self.reason(),
            starts_at_login: self.system.starts_at_login(),
            update: self.update,
        })
    }

    /// One line for the tray tooltip.
    pub fn status(&self) -> String {
        menu::status(self.engine.state(), self.engine.until_break(), self.reason())
    }

    /// Time until the break during its warning, for a countdown. Nothing if the user removed
    /// the reminder.
    pub fn warning_left(&self) -> Option<Duration> {
        let State::Warning { until, kind } = self.engine.state() else { return None };
        let words = &self.store.settings().messages;
        let reminder = match kind {
            BreakKind::Short => &words.short_reminder,
            BreakKind::Long => &words.long_reminder,
        };
        (!reminder.is_empty()).then(|| until.saturating_sub(self.system.now()))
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

    /// What breaks are waiting for, if there is more to say than the state itself.
    fn reason(&self) -> Option<&str> {
        let app = match self.engine.state() {
            State::Held if self.quiet => return Some("Do Not Disturb"),
            State::Held => &self.calling_app,
            State::AppPaused => &self.pausing_app,
            _ => return None,
        };
        app.as_ref().map(|(_, name)| name.as_str())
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

    /// Whether a call should hold the break that is due. Asking takes a helper process, so this
    /// is only right when a break is near.
    fn check_call(&mut self, now: Duration) -> bool {
        let look = self.store.settings().hold_during_calls && self.engine.break_is_near(now);
        let app = if look { self.system.calling_app() } else { None };
        if app.as_ref() != self.calling_app.as_ref().map(|(program, _)| program) {
            self.calling_app = app.map(|program| {
                let name = self.system.app_title(&program);
                (program, format!("call in {name}"))
            });
        }
        self.calling_app.is_some()
    }

    /// Whether someone who touches nothing is watching a video or listening to a call.
    fn check_presence(&mut self, now: Duration, idle: Duration) -> bool {
        if idle < AWAY_AFTER {
            self.seen = None;
            return false;
        }
        match self.engine.state() {
            State::Working | State::Warning { .. } | State::Cooldown { .. } | State::Held => {}
            State::Paused { until: Some(until) } if now >= until => {}
            _ => return false,
        }
        match self.seen {
            Some((false, _)) => false,
            Some((true, at)) if now < at + LOOK_AGAIN => true,
            _ => {
                let settings = self.store.settings();
                let there = (settings.notice_videos && self.system.video_playing())
                    || (settings.hold_during_calls && self.system.calling_app().is_some());
                self.seen = Some((there, now));
                there
            }
        }
    }

    fn inputs(&mut self) -> Inputs {
        self.check_front_app();
        let (now, idle) = (self.system.now(), self.system.idle());
        let fullscreen = self.system.fullscreen();
        let settings = self.store.settings();
        let presenting = fullscreen && settings.hold_during_fullscreen;
        let quiet = settings.hold_during_do_not_disturb && self.system.do_not_disturb();
        self.quiet = quiet && !presenting;
        let pause_app = self.pausing_app.is_some();
        // The helpers are only started when their answer makes a difference.
        let decided = presenting || pause_app;
        let call = !decided && !quiet && self.check_call(now);
        Inputs {
            pause_app,
            call,
            quiet,
            watching: !decided && !call && self.check_presence(now, idle),
            now,
            idle,
            fullscreen,
            local: self.system.local_time(),
        }
    }

    /// Only when a notification would not get in the way.
    fn look_for_update(&mut self, inputs: &Inputs) {
        let busy = inputs.fullscreen || inputs.pause_app || inputs.quiet || self.kill_at.is_some();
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
            Some(Effect::Nudge(nudge)) => {
                let settings = self.store.settings();
                let (title, length) = match nudge {
                    Nudge::Blink => (settings.messages.blink.clone(), BLINK_NOTE),
                    Nudge::Posture => (settings.messages.posture.clone(), POSTURE_NOTE),
                };
                let on_call = settings.hold_during_calls && self.system.calling_app().is_some();
                if !title.is_empty() && !on_call {
                    self.system.show_note(&BreakArgs {
                        length,
                        kind: BreakKind::Short,
                        strict: false,
                        snooze: false,
                        note: Some(nudge),
                        style: BreakStyle::Popup,
                        title,
                        text: String::new(),
                        guide: false,
                        picture: String::new(),
                    });
                }
            }
            Some(Effect::StartBreak { kind, length, strict, snooze }) => {
                let settings = self.store.settings();
                let words = &settings.messages;
                let (title, text) = match kind {
                    BreakKind::Short => (words.short_title.clone(), words.short_text.clone()),
                    BreakKind::Long => (words.long_title.clone(), words.long_text.clone()),
                };
                let style = settings.break_style;
                let args = BreakArgs {
                    length,
                    kind,
                    strict,
                    snooze,
                    note: None,
                    guide: kind == BreakKind::Long && settings.long_breaks.exercises,
                    picture: settings.background_picture.clone(),
                    style,
                    title,
                    text,
                };
                match self.system.start_break(&args) {
                    Ok(()) => {
                        self.kill_at = Some(self.system.now() + length + KILL_AFTER);
                        let line = self.store.settings().scripts.break_starts.clone();
                        self.script(&line, &[("EYEPROTECT_BREAK", history::kind_word(kind))]);
                    }
                    Err(e) => {
                        self.break_failed(&format!("could not start the break screen: {e}"));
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
        shortcut::Shortcut,
    };
    use std::{
        cell::{Cell, RefCell},
        io,
        path::{Path, PathBuf},
        rc::Rc,
    };

    #[derive(Default)]
    struct Fake {
        idle: Duration,
        call: &'static str,
        call_checks: Cell<u32>,
        do_not_disturb: bool,
        playing: bool,
        playing_checks: Cell<u32>,
        now: Duration,
        fullscreen: bool,
        front: &'static str,
        front_checks: Cell<u32>,
        warnings: Vec<String>,
        sounds: u32,
        sound: String,
        scripts: Vec<String>,
        kills: u32,
        breaks: Vec<BreakArgs>,
        notes: Vec<BreakArgs>,
        shortcuts: Vec<String>,
        refuse_shortcuts: bool,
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
            self.0.borrow().idle
        }
        fn calling_app(&self) -> Option<PathBuf> {
            let fake = self.0.borrow();
            fake.call_checks.set(fake.call_checks.get() + 1);
            (!fake.call.is_empty()).then(|| PathBuf::from(fake.call))
        }
        fn video_playing(&self) -> bool {
            let fake = self.0.borrow();
            fake.playing_checks.set(fake.playing_checks.get() + 1);
            fake.playing
        }
        fn do_not_disturb(&self) -> bool {
            self.0.borrow().do_not_disturb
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
        fn play_sound(&mut self, file: &str) {
            let mut fake = self.0.borrow_mut();
            fake.sounds += 1;
            fake.sound = file.into();
        }
        fn run_script(&mut self, line: &str, about: &[(&str, &str)]) -> io::Result<()> {
            self.0.borrow_mut().scripts.push(format!("{line} {about:?}"));
            Ok(())
        }
        fn start_break(&mut self, args: &BreakArgs) -> io::Result<()> {
            let mut fake = self.0.borrow_mut();
            if fake.refuse_breaks {
                return Err(io::Error::other("no"));
            }
            fake.breaks.push(args.clone());
            Ok(())
        }
        fn show_note(&mut self, args: &BreakArgs) {
            self.0.borrow_mut().notes.push(args.clone());
        }
        fn set_shortcuts(&mut self, s: &Shortcuts) -> Vec<Shortcut> {
            let mut fake = self.0.borrow_mut();
            let keys: Vec<_> = [s.pause, s.take_break].into_iter().flatten().collect();
            fake.shortcuts.push(format!("{} keys", keys.len()));
            if fake.refuse_shortcuts {
                keys
            } else {
                vec![]
            }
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
            snooze: true,
            note: None,
            guide: false,
            picture: String::new(),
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

    fn says_not_opening(r: &Rig) -> (usize, bool) {
        let told = r.fake.borrow().warnings.iter().filter(|w| *w == NOT_OPENING).count();
        (told, r.app.menu().contains(&Item::Label(NOT_OPENING.into())))
    }

    #[test]
    fn says_when_the_break_screen_keeps_failing() {
        let mut r = Rig::new("");
        let fail = |r: &mut Rig, code| {
            r.app.action(Action::TakeBreak);
            r.app.break_exited(code);
        };
        fail(&mut r, 1);
        assert_eq!(says_not_opening(&r), (0, false), "once can be chance");
        fail(&mut r, 1);
        assert_eq!(says_not_opening(&r), (1, true));
        fail(&mut r, 1);
        assert_eq!(says_not_opening(&r), (1, true), "one notification is enough");
        fail(&mut r, 10);
        assert_eq!(says_not_opening(&r), (1, false), "it works again");
        fail(&mut r, 1);
        assert_eq!(says_not_opening(&r), (1, false), "counts from the start again");
    }

    #[test]
    fn says_when_the_break_screen_cannot_be_started() {
        let mut r = Rig::new("");
        r.fake.borrow_mut().refuse_breaks = true;
        r.run(20 * MIN);
        assert_eq!(says_not_opening(&r), (0, false));
        r.run(20 * MIN);
        assert_eq!(says_not_opening(&r), (1, true));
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
    fn warning_counts_down_to_the_break() {
        let mut r = Rig::new("break_every_minutes = 1");
        r.run(49);
        assert_eq!(r.app.warning_left(), None);
        r.run(4);
        assert_eq!(r.app.warning_left(), Some(Duration::from_secs(7)));
        r.run(7);
        assert_eq!((r.breaks(), r.app.warning_left()), (1, None));

        let mut r = Rig::new("break_every_minutes = 1\n[messages]\nshort_reminder = ''");
        r.run(53);
        assert_eq!(r.app.warning_left(), None, "the user removed the reminder");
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
    fn a_call_holds_the_break_and_is_named() {
        let mut r = Rig::new("hold_during_calls = true");
        r.fake.borrow_mut().call = "teams.exe";
        r.run(60 * MIN);
        assert_eq!((r.app.status().as_str(), r.app.resting()), ("Held: call in The teams", true));
        assert_eq!(r.breaks(), 0);
        r.fake.borrow_mut().call = "";
        r.run(2 * MIN);
        assert_eq!(r.breaks(), 1);
    }

    #[test]
    fn a_call_is_noticed_right_before_the_break() {
        let mut r = Rig::new("hold_during_calls = true");
        r.run(20 * MIN - 1);
        r.fake.borrow_mut().call = "teams.exe";
        r.run(5 * MIN);
        assert_eq!(r.breaks(), 0);
    }

    #[test]
    fn calls_are_looked_for_only_when_a_break_is_near() {
        let checks = |settings: &str| {
            let mut r = Rig::new(settings);
            r.run(19 * MIN);
            assert_eq!(r.fake.borrow().call_checks.get(), 0, "{settings}");
            r.run(MIN);
            let checks = r.fake.borrow().call_checks.get();
            (checks, r.breaks())
        };
        let quiet = "[blink_reminders]\nenabled = false\n[posture_reminders]\nenabled = false";
        let on = format!("hold_during_calls = true\n{quiet}");
        assert_eq!(checks(&on), (2, 1), "before the warning and before the break");
        assert_eq!(checks(quiet), (0, 1));
    }

    #[test]
    fn nothing_is_asked_about_calls_and_videos_unless_wanted() {
        let mut r = Rig::new("[blink_reminders]\nenabled = true");
        r.fake.borrow_mut().call = "teams.exe";
        r.fake.borrow_mut().playing = true;
        r.run(20 * MIN);
        assert_eq!(r.breaks(), 1);
        r.app.break_exited(0);
        r.fake.borrow_mut().idle = Duration::from_secs(5 * MIN);
        r.run(HOUR);
        assert_eq!(r.app.status(), "Away");
        let fake = r.fake.borrow();
        assert_eq!((fake.call_checks.get(), fake.playing_checks.get()), (0, 0));
    }

    #[test]
    fn listening_to_a_call_is_not_being_away() {
        let mut r = Rig::new("hold_during_calls = true");
        r.fake.borrow_mut().call = "teams.exe";
        r.fake.borrow_mut().idle = Duration::from_secs(10 * MIN);
        r.run(60 * MIN);
        assert_eq!(r.app.status(), "Held: call in The teams");
    }

    #[test]
    fn do_not_disturb_waits_only_when_wanted() {
        for (settings, breaks) in [("", 1), ("hold_during_do_not_disturb = true", 0)] {
            let mut r = Rig::new(settings);
            r.fake.borrow_mut().do_not_disturb = true;
            r.run(20 * MIN);
            assert_eq!(r.breaks(), breaks, "{settings}");
            if breaks == 0 {
                assert_eq!(r.app.status(), "Held: Do Not Disturb");
                r.fake.borrow_mut().fullscreen = true;
                r.run(MIN);
                assert_eq!(r.app.status(), "Held: fullscreen app");
            }
        }
    }

    #[test]
    fn a_playing_video_counts_as_being_there() {
        let mut r = Rig::new("notice_videos = true");
        let checks = |r: &Rig| r.fake.borrow().playing_checks.get();
        r.run(4 * MIN);
        assert_eq!(checks(&r), 0);
        r.fake.borrow_mut().idle = Duration::from_secs(5 * MIN);
        r.fake.borrow_mut().playing = true;
        r.run(4 * MIN);
        assert_eq!((checks(&r), r.app.resting()), (1, false));
        r.fake.borrow_mut().playing = false;
        r.run(3 * MIN);
        assert_eq!((checks(&r), r.app.status().as_str()), (2, "Away"));
    }

    #[test]
    fn an_empty_desk_is_looked_at_only_once() {
        let mut r = Rig::new("notice_videos = true");
        let checks = |r: &Rig| r.fake.borrow().playing_checks.get();
        r.fake.borrow_mut().idle = Duration::from_secs(5 * MIN);
        r.run(10 * HOUR);
        assert_eq!((checks(&r), r.app.status().as_str()), (1, "Away"));
        r.fake.borrow_mut().idle = Duration::ZERO;
        r.run(MIN);
        r.fake.borrow_mut().idle = Duration::from_secs(5 * MIN);
        r.run(HOUR);
        assert_eq!(checks(&r), 2, "looks again the next time");
    }

    #[test]
    fn videos_are_not_looked_for_when_it_does_not_matter() {
        for case in ["paused", "fullscreen"] {
            let mut r = Rig::new("notice_videos = true");
            match case {
                "paused" => _ = r.app.action(Action::PauseUntilResumed),
                _ => r.fake.borrow_mut().fullscreen = true,
            }
            r.fake.borrow_mut().idle = Duration::from_secs(5 * MIN);
            r.run(HOUR);
            assert_eq!(r.fake.borrow().playing_checks.get(), 0, "{case}");
        }
    }

    #[test]
    fn small_reminders_use_own_words_and_skip_calls() {
        let settings = "hold_during_calls = true\n[blink_reminders]\nenabled = true\n[messages]\nblink = 'Blink!'";
        let mut r = Rig::new(settings);
        r.run(5 * MIN);
        let note = r.fake.borrow().notes[0].clone();
        assert_eq!(
            (note.title.as_str(), note.note, note.style),
            ("Blink!", Some(Nudge::Blink), BreakStyle::Popup)
        );
        r.fake.borrow_mut().call = "teams.exe";
        r.run(5 * MIN);
        assert_eq!(r.fake.borrow().notes.len(), 1);
        let mut r = Rig::new(&settings.replace("Blink!", ""));
        r.run(10 * MIN);
        assert_eq!(r.fake.borrow().notes.len(), 0, "no words, no reminder");
    }

    #[test]
    fn the_posture_note_stays_longer_than_the_blink_note() {
        let mut r = Rig::new(
            "break_every_minutes = 60\n[blink_reminders]\nenabled = true\nevery_minutes = 20\n\
             [posture_reminders]\nenabled = true\nevery_minutes = 30",
        );
        r.run(35 * MIN);
        let fake = r.fake.borrow();
        let seen: Vec<_> = fake.notes.iter().map(|n| (n.note, n.length.as_secs())).collect();
        assert_eq!(seen, [(Some(Nudge::Blink), 6), (Some(Nudge::Posture), 10)]);
    }

    #[test]
    fn the_pause_shortcut_works_both_ways() {
        let mut r = Rig::new("");
        r.app.pause_pressed();
        assert_eq!(r.app.status(), "Paused");
        r.app.pause_pressed();
        assert_eq!(r.app.status(), "Next break in 20 min");
        assert_eq!(r.fake.borrow().warnings.len(), 2);
        r.app.action(Action::TakeBreak);
        r.app.pause_pressed();
        r.app.pause_pressed();
        r.app.break_exited(0);
        assert_eq!(r.app.status(), "Next break in 20 min");
    }

    #[test]
    fn refused_shortcuts_are_tried_again() {
        let mut r = Rig::new("");
        r.fake.borrow_mut().refuse_shortcuts = true;
        r.dir.write("[shortcuts]\npause = 'Ctrl+Alt+Q'");
        r.app.action(Action::Reload);
        r.fake.borrow_mut().refuse_shortcuts = false;
        r.app.action(Action::Reload);
        assert_eq!(r.app.menu()[0], Item::Label("Next break in 20 min".into()));
        r.app.action(Action::Reload);
        assert_eq!(r.fake.borrow().shortcuts, ["1 keys", "1 keys"]);
    }

    #[test]
    fn every_ending_of_a_break_is_remembered_and_runs_the_script() {
        for (ending, taken, skipped) in [("late", 1, 0), ("quit", 0, 1), ("crash", 1, 0)] {
            let mut r = Rig::new("keep_history = true\n[scripts]\nbreak_ends = 'c'");
            r.app.action(Action::TakeBreak);
            match ending {
                "late" => r.run(MIN),
                "quit" => _ = r.app.action(Action::Quit),
                _ => r.app.break_exited(101),
            }
            let h = history::last_week(&history::path(&r.dir.file()));
            assert_eq!((h.taken, h.skipped), (taken, skipped), "{ending}");
            assert_eq!(r.fake.borrow().scripts.len(), 1, "{ending}");
        }
    }

    #[test]
    fn history_waits_while_the_file_cannot_be_written() {
        let mut r = Rig::new("keep_history = true");
        let file = history::path(&r.dir.file());
        std::fs::create_dir(&file).unwrap(); // stands in for a file that another app has locked
        r.app.action(Action::TakeBreak);
        r.app.break_exited(0);
        std::fs::remove_dir(&file).unwrap();
        r.app.action(Action::TakeBreak);
        r.app.break_exited(10);
        let h = history::last_week(&file);
        assert_eq!((h.taken, h.skipped), (1, 1));
    }

    #[test]
    fn a_video_counts_when_a_pause_ends_and_while_a_break_is_held() {
        let watch = |r: &mut Rig| {
            r.fake.borrow_mut().idle = Duration::from_secs(6 * MIN);
            r.fake.borrow_mut().playing = true;
        };
        let mut r = Rig::new("notice_videos = true");
        r.app.action(Action::PauseHour);
        watch(&mut r);
        r.run(HOUR + MIN);
        assert_ne!(r.app.status(), "Away");
        let mut r = Rig::new("notice_videos = true\nhold_during_do_not_disturb = true");
        r.fake.borrow_mut().do_not_disturb = true;
        r.run(20 * MIN);
        watch(&mut r);
        r.run(10 * MIN);
        assert_ne!(r.app.status(), "Away");
    }

    #[test]
    fn shortcuts_are_set_only_when_they_change() {
        let mut r = Rig::new("[shortcuts]\npause = 'Ctrl+Alt+P'");
        r.app.action(Action::Reload);
        assert_eq!(r.fake.borrow().shortcuts, ["1 keys"]);
        r.fake.borrow_mut().refuse_shortcuts = true;
        r.dir.write("[shortcuts]\npause = 'Ctrl+Alt+Q'");
        r.app.action(Action::Reload);
        let problem = "Settings problem: another app already uses Ctrl+Alt+Q";
        assert_eq!(r.app.menu()[0], Item::Label(problem.into()));
        r.dir.write("");
        r.app.action(Action::Reload);
        assert_eq!(r.fake.borrow().shortcuts, ["1 keys", "1 keys", "0 keys"]);
        assert_eq!(r.app.menu()[0], Item::Label("Next break in 20 min".into()));
    }

    #[test]
    fn a_used_up_snooze_is_not_offered() {
        let mut r = Rig::new("snooze_limit = 1");
        r.run(20 * MIN);
        r.app.break_exited(11);
        r.run(5 * MIN);
        let snooze: Vec<_> = r.fake.borrow().breaks.iter().map(|b| b.snooze).collect();
        assert_eq!(snooze, [true, false]);
    }

    #[test]
    fn history_is_kept_only_when_wanted() {
        for (settings, expected) in [("", [0, 0, 0]), ("keep_history = true", [1, 2, 1])] {
            let mut r = Rig::new(settings);
            for code in [0, 10] {
                r.app.action(Action::TakeBreak);
                r.app.break_exited(code);
            }
            r.app.action(Action::Skip); // nothing is due, so nothing is skipped
            r.run(20 * MIN - 5);
            r.app.action(Action::Snooze);
            r.run(5 * MIN - 5);
            r.app.action(Action::Skip);
            let h = history::last_week(&history::path(&r.dir.file()));
            assert_eq!([h.taken, h.skipped, h.snoozed], expected, "{settings}");
        }
    }

    #[test]
    fn own_sound_and_scripts_are_used() {
        let mut r = Rig::new(
            "sound = true\nsound_file = 'bell.wav'\n[scripts]\nbreak_starts = 'a b'\nbreak_ends = 'c'",
        );
        r.app.action(Action::TakeBreak);
        r.app.break_exited(0);
        r.app.action(Action::TakeBreak);
        r.app.action(Action::Quit);
        let fake = r.fake.borrow();
        assert_eq!(fake.sound, "bell.wav");
        let start = "a b [(\"EYEPROTECT_BREAK\", \"short\")]";
        let end = |how: &str| format!("c [(\"EYEPROTECT_RESULT\", \"{how}\")]");
        assert_eq!(fake.scripts, [start, &end("taken"), start, &end("skipped")]);
    }

    #[test]
    fn exercises_and_picture_reach_the_break() {
        let mut r = Rig::new(
            "background_picture = 'p.jpg'\n[long_breaks]\nenabled = true\nafter_minutes = 40\nexercises = true",
        );
        r.run(20 * MIN);
        r.app.break_exited(0);
        r.run(20 * MIN);
        let fake = r.fake.borrow();
        let seen: Vec<_> = fake.breaks.iter().map(|b| (b.guide, b.picture.as_str())).collect();
        assert_eq!(seen, [(false, "p.jpg"), (true, "p.jpg")]);
    }

    #[test]
    fn a_terminal_can_control_it() {
        let mut r = Rig::new("");
        let mut send = |c| control::answer_text(r.app.control(c).0);
        assert_eq!(send(Control::Status), "Next break in 20 min");
        assert_eq!(send(Control::Pause(Some(30))), "Paused");
        r.run(30 * MIN);
        let mut send = |c| control::answer_text(r.app.control(c).0);
        assert_eq!(send(Control::Status), "Next break in 20 min");
        assert_eq!(send(Control::Break), "On a break");
        assert_eq!(r.app.control(Control::Quit).1, Request::Quit);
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
