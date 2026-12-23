//! Commands from a terminal, such as `eyeprotect pause 30`, and the answers to them. Both travel
//! to the background app and back as plain numbers.
use eyeprotect_core::engine::State;
use std::time::Duration;

pub const HELP: &str = "\
eyeprotect                 start in the background
eyeprotect status          show what it is doing
eyeprotect break           take a break now
eyeprotect pause [minutes] pause, until resumed or for a while (1 to 1440)
eyeprotect resume          end the pause
eyeprotect snooze          snooze the break that is due
eyeprotect skip            skip the break that is due
eyeprotect quit            close it
eyeprotect --version       show the version";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Status,
    Break,
    Pause(Option<u16>),
    Resume,
    Snooze,
    Skip,
    Quit,
}

impl Control {
    pub fn parse(word: &str, minutes: Option<&str>) -> Option<Control> {
        let control = match word {
            "pause" => {
                let limit = |m: &u16| (1..=1440).contains(m);
                let minutes = match minutes {
                    Some(text) => Some(text.parse().ok().filter(limit)?),
                    None => None,
                };
                return Some(Control::Pause(minutes));
            }
            "status" => Control::Status,
            "break" => Control::Break,
            "resume" => Control::Resume,
            "snooze" => Control::Snooze,
            "skip" => Control::Skip,
            "quit" => Control::Quit,
            _ => return None,
        };
        minutes.is_none().then_some(control)
    }

    pub fn to_numbers(self) -> (usize, isize) {
        match self {
            Control::Status => (1, 0),
            Control::Break => (2, 0),
            Control::Pause(minutes) => (3, minutes.unwrap_or(0) as isize),
            Control::Resume => (4, 0),
            Control::Snooze => (5, 0),
            Control::Skip => (6, 0),
            Control::Quit => (7, 0),
        }
    }

    pub fn from_numbers(which: usize, minutes: isize) -> Option<Control> {
        Some(match which {
            1 => Control::Status,
            2 => Control::Break,
            3 => Control::Pause(u16::try_from(minutes).ok().filter(|m| (1..=1440).contains(m))),
            4 => Control::Resume,
            5 => Control::Snooze,
            6 => Control::Skip,
            7 => Control::Quit,
            _ => return None,
        })
    }
}

/// Never 0, which is what Windows returns when nobody answers.
pub fn answer(state: State, until_break: Option<Duration>) -> isize {
    let minutes = until_break.unwrap_or_default().as_secs().div_ceil(60).max(1) as isize;
    let state = match state {
        State::Working => 1,
        State::Warning { .. } | State::Cooldown { .. } => 2,
        State::Break { .. } => 3,
        State::Held => 4,
        State::Away => 5,
        State::AppPaused => 6,
        State::Paused { .. } => 7,
        State::OffHours => 8,
    };
    minutes << 8 | state
}

pub fn answer_text(answer: isize) -> String {
    match answer & 0xFF {
        1 => format!("Next break in {} min", answer >> 8),
        2 => "Break starting".into(),
        3 => "On a break".into(),
        4 => "A break is waiting: fullscreen app, call or Do Not Disturb".into(),
        5 => "Away".into(),
        6 => "Paused for an app".into(),
        7 => "Paused".into(),
        8 => "Outside working hours".into(),
        _ => "Unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_survive_the_trip() {
        for (word, minutes, control) in [
            ("status", None, Control::Status),
            ("break", None, Control::Break),
            ("pause", None, Control::Pause(None)),
            ("pause", Some("30"), Control::Pause(Some(30))),
            ("resume", None, Control::Resume),
            ("snooze", None, Control::Snooze),
            ("skip", None, Control::Skip),
            ("quit", None, Control::Quit),
        ] {
            assert_eq!(Control::parse(word, minutes), Some(control));
            let (which, minutes) = control.to_numbers();
            assert_eq!(Control::from_numbers(which, minutes), Some(control));
            assert!(HELP.contains(word));
        }
    }

    #[test]
    fn nonsense_is_refused() {
        for (word, minutes) in
            [("pause", "0"), ("pause", "1441"), ("pause", "x"), ("quit", "5"), ("stop", "1")]
        {
            assert_eq!(Control::parse(word, Some(minutes)), None, "{word} {minutes}");
        }
        assert_eq!(Control::from_numbers(0, 0), None);
        assert_eq!(Control::from_numbers(3, -7), Some(Control::Pause(None)));
    }

    #[test]
    fn answers_are_readable_and_never_zero() {
        let left = Some(Duration::from_secs(11 * 60 + 1));
        assert_eq!(answer_text(answer(State::Working, left)), "Next break in 12 min");
        assert_eq!(answer_text(answer(State::Paused { until: None }, None)), "Paused");
        assert_ne!(answer(State::Away, None), 0);
    }
}
