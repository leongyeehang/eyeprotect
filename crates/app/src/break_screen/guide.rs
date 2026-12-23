//! A few gentle eye movements to follow during a long break. The eye on screen shows each one.
use super::blink::smooth;
use std::{f32::consts::TAU, time::Duration};

const STEPS: [&str; 5] = [
    "Follow the eye slowly from side to side",
    "Now up and down",
    "Now in slow circles",
    "Close your eyes and relax",
    "Look at something far away and blink",
];
/// How far the eye looks away from the middle, on its 200 by 100 grid.
const SIDE: f32 = 46.0;
const UP: f32 = 16.0;
const PERIOD: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub number: usize,
    pub gaze: (f32, f32),
    /// Set where the eye should not blink as usual.
    pub open: Option<f32>,
}

/// Every word the guide may show, to find fonts for.
pub fn words() -> String {
    STEPS.concat()
}

impl Step {
    /// The steps share the break equally.
    pub fn at(now: Duration, length: Duration, animate: bool) -> Step {
        let each = length.as_secs_f32() / STEPS.len() as f32;
        let number = ((now.as_secs_f32() / each) as usize).min(STEPS.len() - 1);
        let t = now.as_secs_f32() - number as f32 * each;
        let turn = t / PERIOD * TAU;
        let (gaze, open) = match number {
            0 => ((turn.sin() * SIDE, 0.0), Some(1.0)),
            1 => ((0.0, -turn.sin() * UP), Some(1.0)),
            // Starts at the top without a jump.
            2 => ((turn.sin() * SIDE, -turn.cos() * UP * smooth((t / 0.7).min(1.0))), Some(1.0)),
            3 => ((0.0, 0.0), Some(1.0 - 0.96 * smooth((t / 0.7).min(1.0)))),
            _ => ((0.0, 0.0), None),
        };
        match animate {
            true => Step { number, gaze, open },
            false => Step { number, gaze: (0.0, 0.0), open: None },
        }
    }

    pub fn title(&self) -> &'static str {
        STEPS[self.number]
    }

    pub fn text(&self) -> String {
        format!("{} of {}", self.number + 1, STEPS.len())
    }

    /// How long the picture stays the same, or nothing while the eye moves.
    pub fn still_for(&self, now: Duration, length: Duration) -> Option<Duration> {
        let end = length * (self.number as u32 + 1) / STEPS.len() as u32;
        match self.open {
            Some(open) if open > 0.05 => None,
            _ => Some(end.saturating_sub(now)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTH: Duration = Duration::from_secs(300);
    fn at(ms: u64) -> Step {
        Step::at(Duration::from_millis(ms), LENGTH, true)
    }

    #[test]
    fn steps_share_the_break() {
        let numbers: Vec<_> = (0..5).map(|n| at(n * 60_000 + 30_000).number).collect();
        assert_eq!(numbers, [0, 1, 2, 3, 4]);
        assert_eq!(at(400_000).number, 4, "late frames stay on the last step");
        assert_eq!(at(0).text(), "1 of 5");
    }

    #[test]
    fn the_eye_moves_smoothly_and_stays_inside() {
        for ms in (0..299_990).step_by(10) {
            let (a, b) = (at(ms), at(ms + 10));
            let step = (a.gaze.0 - b.gaze.0).hypot(a.gaze.1 - b.gaze.1);
            assert!(a.number != b.number || step < 1.0, "{step} at {ms}");
            assert!(a.gaze.0.abs() <= SIDE && a.gaze.1.abs() <= UP);
        }
    }

    #[test]
    fn nothing_moves_when_windows_animations_are_off() {
        for ms in (0..300_000).step_by(1000) {
            let step = Step::at(Duration::from_millis(ms), LENGTH, false);
            assert_eq!((step.gaze, step.open), ((0.0, 0.0), None));
            assert!(step.still_for(Duration::from_millis(ms), LENGTH).is_some());
        }
    }
}
