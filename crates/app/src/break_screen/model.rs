//! What input means during a break. Times are measured from the start of the break.
use crate::platform::BreakArgs;
use eyeprotect_core::engine::Outcome;
use std::time::Duration;

/// Ignore early input, so typing when the screen appears does not dismiss it.
pub const GRACE: Duration = Duration::from_secs(1);
/// How long to hold Esc or the button to leave a strict break.
pub const HOLD: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Escape { down: bool },
    SnoozeKey,
    SnoozeClick,
    SkipClick,
    HoldButton { down: bool },
    CloseRequested,
    FocusLost,
}

pub struct Model {
    length: Duration,
    strict: bool,
    snooze: bool,
    /// When Esc and the exit button were pressed, tracked apart so one cannot cancel the other.
    key_since: Option<Duration>,
    button_since: Option<Duration>,
}

impl Model {
    pub fn new(args: &BreakArgs) -> Model {
        Model {
            length: args.length,
            strict: args.strict,
            snooze: args.snooze,
            key_since: None,
            button_since: None,
        }
    }

    pub fn input(&mut self, i: Input, now: Duration) -> Option<Outcome> {
        // No grace period here: nobody holds a key for five seconds by accident.
        if self.strict {
            match i {
                Input::Escape { down: true } => _ = self.key_since.get_or_insert(now),
                Input::HoldButton { down: true } => _ = self.button_since.get_or_insert(now),
                Input::Escape { down: false } => self.key_since = None,
                Input::HoldButton { down: false } => self.button_since = None,
                Input::FocusLost => (self.key_since, self.button_since) = (None, None),
                _ => {}
            }
            return None;
        }
        if now < GRACE {
            return None;
        }
        match i {
            Input::Escape { down: true } | Input::SkipClick | Input::CloseRequested => {
                Some(Outcome::Skipped)
            }
            Input::SnoozeKey | Input::SnoozeClick if self.snooze => Some(Outcome::Snoozed),
            _ => None,
        }
    }

    pub fn tick(&mut self, now: Duration) -> Option<Outcome> {
        if now >= self.length {
            Some(Outcome::Completed)
        } else if self.hold_since().is_some_and(|since| now >= since + HOLD) {
            Some(Outcome::Skipped)
        } else {
            None
        }
    }

    /// Rounded up, so the screen never shows 0 while the break is still running.
    pub fn seconds_left(&self, now: Duration) -> u64 {
        self.length.saturating_sub(now).as_millis().div_ceil(1000) as u64
    }

    fn hold_since(&self) -> Option<Duration> {
        self.key_since.into_iter().chain(self.button_since).min()
    }

    /// 0.0 to 1.0 while leaving a strict break.
    pub fn hold_progress(&self, now: Duration) -> f32 {
        self.hold_since()
            .map_or(0.0, |s| now.saturating_sub(s).as_secs_f32() / HOLD.as_secs_f32())
            .min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use Input::*;
    use Outcome::*;

    fn at(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }
    fn model(strict: bool) -> Model {
        let args =
            ["--break-screen", "--seconds", "20", "--kind", "short", "--style", "fullscreen"];
        match crate::cli::parse_args(args.into_iter().map(String::from)) {
            Ok(crate::cli::Mode::BreakScreen(args)) => Model::new(&BreakArgs { strict, ..args }),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn completes_on_time() {
        let mut m = model(false);
        assert_eq!(m.tick(at(19.9)), None);
        assert_eq!(m.tick(at(20.0)), Some(Completed));
    }

    #[test]
    fn snooze_can_be_used_up() {
        for input in [SnoozeKey, SnoozeClick] {
            let mut m = Model { snooze: false, ..model(false) };
            assert_eq!(m.input(input, at(2.0)), None);
            assert_eq!(m.input(SkipClick, at(2.0)), Some(Skipped));
        }
    }

    #[test]
    fn countdown_rounds_up() {
        let m = model(false);
        for (now, left) in [(0.0, 20), (0.1, 20), (1.0, 19), (19.5, 1), (20.0, 0), (25.0, 0)] {
            assert_eq!(m.seconds_left(at(now)), left, "at {now}");
        }
    }

    #[test]
    fn early_input_is_ignored() {
        for (input, outcome) in [
            (Escape { down: true }, Skipped),
            (SnoozeKey, Snoozed),
            (SnoozeClick, Snoozed),
            (SkipClick, Skipped),
        ] {
            let mut m = model(false);
            assert_eq!(m.input(input, at(0.9)), None);
            assert_eq!(m.input(input, at(1.1)), Some(outcome));
        }
    }

    #[test]
    fn strict_needs_five_second_hold() {
        for (down, up) in [
            (Escape { down: true }, Escape { down: false }),
            (HoldButton { down: true }, HoldButton { down: false }),
        ] {
            let mut m = model(true);
            assert_eq!(m.input(down, at(2.0)), None);
            assert_eq!(m.tick(at(6.9)), None);
            assert_eq!(m.tick(at(7.0)), Some(Skipped));

            for interruption in [up, FocusLost] {
                let mut m = model(true);
                m.input(down, at(2.0));
                m.input(interruption, at(4.0));
                assert_eq!(m.tick(at(8.0)), None);
                m.input(down, at(8.0));
                assert_eq!(m.tick(at(12.9)), None);
                assert_eq!(m.tick(at(13.0)), Some(Skipped));
            }
        }
    }

    #[test]
    fn key_repeat_does_not_restart_hold() {
        let mut m = model(true);
        for t in [2.0, 2.5, 3.0, 6.0] {
            m.input(Escape { down: true }, at(t));
        }
        assert_eq!(m.tick(at(7.0)), Some(Skipped));
    }

    #[test]
    fn strict_hold_may_start_at_once() {
        for down in [Escape { down: true }, HoldButton { down: true }] {
            let mut m = model(true);
            m.input(down, at(0.2));
            assert_eq!(m.tick(at(5.1)), None);
            assert_eq!(m.tick(at(5.2)), Some(Skipped));
        }
    }

    #[test]
    fn mouse_does_not_cancel_a_held_key() {
        let mut m = model(true);
        m.input(Escape { down: true }, at(2.0));
        m.input(HoldButton { down: true }, at(3.0));
        m.input(HoldButton { down: false }, at(4.0));
        assert_eq!(m.tick(at(7.0)), Some(Skipped));
    }

    #[test]
    fn hold_progress_grows() {
        let mut m = model(true);
        assert_eq!(m.hold_progress(at(2.0)), 0.0);
        m.input(Escape { down: true }, at(2.0));
        assert!((m.hold_progress(at(4.5)) - 0.5).abs() < 0.001);
        assert_eq!(m.hold_progress(at(30.0)), 1.0);
    }

    #[test]
    fn strict_ignores_snooze_and_close() {
        let mut m = model(true);
        for input in [SnoozeKey, SnoozeClick, SkipClick, CloseRequested] {
            assert_eq!(m.input(input, at(2.0)), None);
        }
        assert_eq!(model(false).input(CloseRequested, at(2.0)), Some(Skipped));
    }
}
