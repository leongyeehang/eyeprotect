//! The slow blink that people can follow with their own eyes.
use std::time::Duration;

const CYCLE: f32 = 5.0;
const CLOSING: f32 = 3.1;
const CLOSED: f32 = 3.8;
const OPENING: f32 = 4.2;
/// A closed eye keeps a thin line of light, so it does not seem to vanish.
const SHUT: f32 = 0.04;

/// How far the eye is open, from nearly 0.0 to 1.0.
pub fn openness(now: Duration, animate: bool) -> f32 {
    let t = now.as_secs_f32() % CYCLE;
    if !animate || t < CLOSING {
        return 1.0;
    }
    let closed = match t {
        t if t < CLOSED => smooth((t - CLOSING) / (CLOSED - CLOSING)),
        t if t < OPENING => 1.0,
        t => 1.0 - smooth((t - OPENING) / (CYCLE - OPENING)),
    };
    1.0 - closed * (1.0 - SHUT)
}

/// How long the eye stays as it is, or nothing while it moves.
pub fn still_for(now: Duration, animate: bool) -> Option<Duration> {
    let t = now.as_secs_f32() % CYCLE;
    match t {
        _ if !animate => Some(Duration::MAX),
        t if t < CLOSING => Some(Duration::from_secs_f32(CLOSING - t)),
        t if (CLOSED..OPENING).contains(&t) => Some(Duration::from_secs_f32(OPENING - t)),
        _ => None,
    }
}

pub fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn blinks_once_every_five_seconds() {
        for cycle in [0, 5000, 20_000] {
            assert_eq!(openness(at(cycle + 1000), true), 1.0);
            assert!(openness(at(cycle + 4000), true) < 0.05);
        }
    }

    #[test]
    fn moves_smoothly() {
        for ms in 0..10_000 {
            let step = openness(at(ms), true) - openness(at(ms + 1), true);
            assert!(step.abs() < 0.005, "{step} at {ms}");
        }
    }

    #[test]
    fn stays_open_without_animations() {
        assert!((0..100).all(|n| openness(at(n * 100), false) == 1.0));
        assert_eq!(still_for(at(3500), false), Some(Duration::MAX));
    }

    #[test]
    fn still_times_are_truly_still() {
        let mut moving = 0;
        for ms in (0..5000).step_by(10) {
            match still_for(at(ms), true) {
                Some(wait) => {
                    let end = at(ms) + wait.saturating_sub(at(1));
                    assert!((openness(at(ms), true) - openness(end, true)).abs() < 0.001, "{ms}");
                }
                None => moving += 1,
            }
        }
        assert!((145..=155).contains(&moving), "{moving}");
    }
}
