use crate::{hours::LocalTime, settings::Settings};
use std::time::Duration;

pub const WARNING: Duration = Duration::from_secs(10);
pub const SNOOZE: Duration = Duration::from_secs(5 * 60);
pub const AWAY_AFTER: Duration = Duration::from_secs(5 * 60);
pub const COOLDOWN: Duration = Duration::from_secs(30);
pub const CHECK_EVERY: Duration = Duration::from_secs(30);

/// What the system reports. `now` must keep running while the computer sleeps.
#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub now: Duration,
    pub idle: Duration,
    pub fullscreen: bool,
    /// An app the user chose to pause for is in front.
    pub pause_app: bool,
    pub local: LocalTime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BreakKind {
    Short,
    Long,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Completed,
    Skipped,
    Snoozed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Working,
    Warning {
        until: Duration,
        kind: BreakKind,
    },
    Break {
        kind: BreakKind,
    },
    /// A break is due, but a fullscreen app is active.
    Held,
    /// The fullscreen app just closed.
    Cooldown {
        until: Duration,
    },
    Away,
    /// Frozen while a chosen app is in front.
    AppPaused,
    Paused {
        until: Option<Duration>,
    },
    OffHours,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    TakeBreakNow,
    Snooze,
    Skip,
    Pause(Option<Duration>),
    Resume,
    BreakEnded(Outcome),
    SetSettings(Box<Settings>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Warn { kind: BreakKind },
    StartBreak { kind: BreakKind, length: Duration, strict: bool },
}

pub struct Engine {
    settings: Settings,
    state: State,
    last: Duration,
    /// Work since the last break, skip or snooze.
    worked: Duration,
    /// Work since the last long break.
    long_worked: Duration,
    /// The kind of break that was snoozed, if one was.
    snoozed: Option<BreakKind>,
    /// The pause that applies once the current break ends.
    interrupted_pause: Option<State>,
}

impl Engine {
    pub fn new(settings: Settings, now: Duration) -> Engine {
        Engine {
            settings,
            state: State::Working,
            last: now,
            worked: Duration::ZERO,
            long_worked: Duration::ZERO,
            snoozed: None,
            interrupted_pause: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Time until the break screen appears, while a break is being counted down.
    pub fn until_break(&self) -> Option<Duration> {
        match self.state {
            State::Working => Some(self.remaining()),
            State::Warning { until, .. } => Some(until.saturating_sub(self.last)),
            _ => None,
        }
    }

    /// How long the caller may wait before the next `tick`.
    pub fn next_check(&self) -> Duration {
        let deadline = match self.state {
            State::Working => self.remaining().saturating_sub(WARNING),
            State::Warning { until, .. }
            | State::Cooldown { until }
            | State::Paused { until: Some(until) } => until.saturating_sub(self.last),
            _ => CHECK_EVERY,
        };
        deadline.min(CHECK_EVERY)
    }

    pub fn tick(&mut self, i: &Inputs) -> Option<Effect> {
        let mut gap = i.now.saturating_sub(self.last);
        self.last = i.now;

        match self.state {
            State::Break { .. } => return None,
            State::Paused { until: Some(until) } if i.now >= until => {
                self.state = State::Working;
                gap = Duration::ZERO;
            }
            State::Paused { .. } => return None,
            _ => {}
        }
        if !self.settings.working_hours.contains(i.local) {
            self.start_fresh(State::OffHours);
            return None;
        }
        if self.state == State::OffHours {
            self.start_fresh(State::Working);
            return None;
        }
        if gap >= AWAY_AFTER {
            self.start_fresh(State::Working);
            gap = Duration::ZERO;
        }
        if i.pause_app {
            self.state = State::AppPaused;
            return None;
        }
        if self.state == State::AppPaused {
            self.state = State::Working;
            return None;
        }
        // Someone watching or presenting in fullscreen is present without touching anything.
        let hold = self.settings.hold_during_fullscreen && i.fullscreen;
        if !hold && i.idle >= AWAY_AFTER {
            self.start_fresh(State::Away);
            return None;
        }
        if self.state == State::Away {
            self.start_fresh(State::Working);
            return None;
        }

        self.worked += gap;
        self.long_worked += gap;
        match self.state {
            State::Working if self.remaining() <= WARNING => {
                if hold {
                    self.state = State::Held;
                    return None;
                }
                self.warn()
            }
            State::Warning { .. } | State::Cooldown { .. } if hold => {
                self.state = State::Held;
                None
            }
            State::Warning { until, kind } if i.now >= until => self.start_break(kind),
            State::Held if !hold => {
                self.state = State::Cooldown { until: i.now + COOLDOWN };
                None
            }
            State::Cooldown { until } if i.now >= until => self.warn(),
            _ => None,
        }
    }

    pub fn command(&mut self, c: Command, i: &Inputs) -> Option<Effect> {
        match c {
            Command::TakeBreakNow => {
                match self.state {
                    State::Break { .. } => return None,
                    State::Paused { .. } => self.interrupted_pause = Some(self.state),
                    _ => {}
                }
                self.start_break(self.due_kind())
            }
            Command::Skip => self.dismiss(Outcome::Skipped, i.now),
            Command::Snooze => self.dismiss(Outcome::Snoozed, i.now),
            Command::BreakEnded(outcome) => {
                if let State::Break { kind } = self.state {
                    self.finish(kind, outcome, i.now);
                    self.state = self.interrupted_pause.take().unwrap_or(State::Working);
                }
                None
            }
            Command::Pause(length) => {
                let paused = State::Paused { until: length.map(|d| i.now + d) };
                if matches!(self.state, State::Break { .. }) {
                    self.interrupted_pause = Some(paused);
                } else {
                    self.last = i.now;
                    self.state = paused;
                }
                None
            }
            Command::Resume => {
                if matches!(self.state, State::Paused { .. }) {
                    self.last = i.now;
                    self.state = State::Working;
                }
                None
            }
            Command::SetSettings(settings) => {
                self.settings = *settings;
                match self.state {
                    State::Held if !self.settings.hold_during_fullscreen => {
                        self.last = i.now;
                        self.warn()
                    }
                    // Not due any more, for example after correcting a mistyped number.
                    State::Warning { .. } if self.remaining() > WARNING => {
                        self.state = State::Working;
                        None
                    }
                    State::Working => self.tick(i),
                    _ => None,
                }
            }
        }
    }

    fn remaining(&self) -> Duration {
        let target = if self.snoozed.is_some() { SNOOZE } else { self.settings.break_every };
        target.saturating_sub(self.worked)
    }

    fn due_kind(&self) -> BreakKind {
        let long = &self.settings.long_breaks;
        let due = long.enabled && self.long_worked + WARNING >= long.after;
        if due || self.snoozed == Some(BreakKind::Long) {
            BreakKind::Long
        } else {
            BreakKind::Short
        }
    }

    fn warn(&mut self) -> Option<Effect> {
        let kind = self.due_kind();
        self.state = State::Warning { until: self.last + WARNING, kind };
        Some(Effect::Warn { kind })
    }

    fn start_break(&mut self, kind: BreakKind) -> Option<Effect> {
        self.state = State::Break { kind };
        let length = match kind {
            BreakKind::Short => self.settings.break_length,
            BreakKind::Long => self.settings.long_breaks.length,
        };
        Some(Effect::StartBreak { kind, length, strict: self.settings.strict })
    }

    /// Snooze or skip from the tray, before the break screen appears.
    fn dismiss(&mut self, outcome: Outcome, now: Duration) -> Option<Effect> {
        let kind = match self.state {
            State::Warning { kind, .. } => kind,
            State::Held | State::Cooldown { .. } => self.due_kind(),
            _ => return None,
        };
        if !self.settings.strict {
            self.finish(kind, outcome, now);
            self.state = State::Working;
        }
        None
    }

    fn finish(&mut self, kind: BreakKind, outcome: Outcome, now: Duration) {
        self.last = now;
        self.worked = Duration::ZERO;
        self.snoozed = (outcome == Outcome::Snoozed).then_some(kind);
        if kind == BreakKind::Long && outcome != Outcome::Snoozed {
            self.long_worked = Duration::ZERO;
        }
    }

    fn start_fresh(&mut self, state: State) {
        self.state = state;
        self.worked = Duration::ZERO;
        self.long_worked = Duration::ZERO;
        self.snoozed = None;
    }
}
