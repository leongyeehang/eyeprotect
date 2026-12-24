use eyeprotect_core::{
    engine::*,
    hours::LocalTime,
    settings::{Reminders, Settings},
};
use std::time::Duration;
use BreakKind::*;
use Outcome::*;

const fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}
const fn mins(m: u64) -> Duration {
    secs(m * 60)
}
const WARN: Effect = Effect::Warn { kind: Short };
const START: Effect =
    Effect::StartBreak { kind: Short, length: secs(20), strict: false, snooze: true };
const START_LONG: Effect =
    Effect::StartBreak { kind: Long, length: mins(5), strict: false, snooze: true };

/// The defaults without the small reminders, so that breaks can be seen alone.
fn only_breaks() -> Settings {
    let off = |every| Reminders { enabled: false, every };
    Settings {
        blink_reminders: off(mins(5)),
        posture_reminders: off(mins(30)),
        ..Settings::default()
    }
}

struct Sim {
    engine: Engine,
    i: Inputs,
}

impl Sim {
    fn new() -> Sim {
        Sim::with(|_| {})
    }
    fn with(edit: impl FnOnce(&mut Settings)) -> Sim {
        let mut settings = only_breaks();
        edit(&mut settings);
        let local = LocalTime { weekday: 0, minute: 600 };
        let i = Inputs {
            now: secs(5000),
            idle: secs(0),
            fullscreen: false,
            pause_app: false,
            call: false,
            quiet: false,
            watching: false,
            local,
        };
        Sim { engine: Engine::new(settings, i.now), i }
    }
    /// Advances in one-second ticks. Times are measured from the start of this run.
    fn run(&mut self, d: Duration) -> Vec<(Duration, Effect)> {
        let start = self.i.now;
        let mut seen = vec![];
        for _ in 0..d.as_secs() {
            self.i.now += secs(1);
            seen.extend(self.engine.tick(&self.i).map(|e| (self.i.now - start, e)));
        }
        seen
    }
    /// One tick after a gap, as when the computer sleeps.
    fn jump(&mut self, d: Duration) -> Option<Effect> {
        self.i.now += d;
        self.engine.tick(&self.i)
    }
    fn send(&mut self, c: Command) -> Option<Effect> {
        self.engine.command(c, &self.i)
    }
    fn left(&self) -> Option<Duration> {
        self.engine.until_break()
    }
    fn state(&self) -> State {
        self.engine.state()
    }
    fn run_to_warning(&mut self) {
        self.run(mins(20) - WARNING);
        assert!(matches!(self.state(), State::Warning { .. }));
    }
    /// Runs until the next break starts, ends it, and returns its kind.
    fn next_break(&mut self, outcome: Outcome) -> BreakKind {
        for _ in 0..mins(300).as_secs() {
            if let Some((_, Effect::StartBreak { kind, .. })) = self.run(secs(1)).pop() {
                self.send(Command::BreakEnded(outcome));
                return kind;
            }
        }
        panic!("no break started");
    }
}

fn long(s: &mut Settings) {
    s.long_breaks.enabled = true;
}
fn office_hours(s: &mut Settings) {
    s.working_hours.enabled = true;
}

#[test]
fn default_cycle() {
    let mut s = Sim::new();
    let cycle = [(secs(1190), WARN), (mins(20), START)];
    assert_eq!(s.run(mins(20)), cycle);
    assert_eq!(s.run(secs(20)), []);
    assert_eq!(s.send(Command::BreakEnded(Completed)), None);
    assert_eq!(s.run(mins(20)), cycle);
}

#[test]
fn skip_during_warning_starts_fresh() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::Skip);
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn skipping_a_break_starts_fresh() {
    let mut s = Sim::new();
    s.run(mins(20));
    s.send(Command::BreakEnded(Skipped));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn snooze_returns_in_five_minutes_without_limit() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::Snooze);
    for _ in 0..4 {
        assert_eq!(s.run(mins(5)), [(secs(290), WARN), (mins(5), START)]);
        s.send(Command::BreakEnded(Snoozed));
    }
    s.run(mins(5));
    s.send(Command::BreakEnded(Completed));
    assert_eq!(s.left(), Some(mins(20)));
}

#[test]
fn snooze_and_skip_when_not_due_are_ignored() {
    let mut s = Sim::new();
    s.run(mins(3));
    s.send(Command::Skip);
    s.send(Command::Snooze);
    assert_eq!(s.left(), Some(mins(17)));
}

#[test]
fn strict_ignores_snooze_and_skip() {
    let mut s = Sim::with(|x| x.strict = true);
    s.run_to_warning();
    s.send(Command::Skip);
    s.send(Command::Snooze);
    let start = Effect::StartBreak { kind: Short, length: secs(20), strict: true, snooze: false };
    assert_eq!(s.run(WARNING), [(WARNING, start)]);
}

#[test]
fn fullscreen_holds_break() {
    let mut s = Sim::new();
    s.i.fullscreen = true;
    assert_eq!(s.run(mins(45)), []);
    assert_eq!(s.state(), State::Held);
    s.i.fullscreen = false;
    assert_eq!(s.run(secs(41)), [(secs(31), WARN), (secs(41), START)]);
}

#[test]
fn fullscreen_during_warning_holds() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.run(secs(5));
    s.i.fullscreen = true;
    assert_eq!(s.run(mins(1)), []);
    assert_eq!(s.state(), State::Held);
}

#[test]
fn fullscreen_again_in_cooldown_holds() {
    let mut s = Sim::new();
    s.i.fullscreen = true;
    s.run(mins(25));
    s.i.fullscreen = false;
    s.run(secs(10));
    assert!(matches!(s.state(), State::Cooldown { .. }));
    s.i.fullscreen = true;
    assert_eq!(s.run(mins(2)), []);
    assert_eq!(s.state(), State::Held);
}

#[test]
fn held_break_can_be_skipped_or_snoozed() {
    for (command, left) in [(Command::Skip, mins(20)), (Command::Snooze, mins(5))] {
        let mut s = Sim::new();
        s.i.fullscreen = true;
        s.run(mins(21));
        s.send(command);
        assert_eq!((s.state(), s.left()), (State::Working, Some(left)));
    }
}

#[test]
fn hold_off_ignores_fullscreen() {
    let mut s = Sim::with(|x| x.hold_during_fullscreen = false);
    s.i.fullscreen = true;
    assert_eq!(s.run(mins(20)), [(secs(1190), WARN), (mins(20), START)]);
}

#[test]
fn turning_hold_off_while_held_warns_at_once() {
    let mut s = Sim::new();
    s.i.fullscreen = true;
    s.run(mins(25));
    let settings = Settings { hold_during_fullscreen: false, ..only_breaks() };
    assert_eq!(s.send(Command::SetSettings(settings.into())), Some(WARN));
}

#[test]
fn idle_five_minutes_is_away() {
    let mut s = Sim::new();
    s.run(mins(10));
    s.i.idle = mins(5) - secs(1);
    s.run(secs(1));
    assert_eq!(s.state(), State::Working);
    s.i.idle = mins(5);
    s.run(secs(1));
    assert_eq!((s.state(), s.left()), (State::Away, None));
    assert_eq!(s.run(mins(60)), []);
    s.i.idle = secs(0);
    s.run(secs(1));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn going_away_cancels_a_warning() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.i.idle = mins(5);
    assert_eq!(s.run(mins(1)), []);
    assert_eq!(s.state(), State::Away);
}

#[test]
fn watching_fullscreen_is_not_away() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.i.fullscreen = true;
    s.i.idle = mins(10);
    s.run(mins(10));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(5))));
    s.run(mins(10));
    assert_eq!(s.state(), State::Held);
}

#[test]
fn sleep_resets() {
    let mut s = Sim::new();
    s.run(mins(15));
    assert_eq!(s.jump(mins(60)), None);
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn sleep_resets_a_held_break_even_in_fullscreen() {
    let mut s = Sim::new();
    s.i.fullscreen = true;
    s.run(mins(25));
    s.jump(mins(60));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn short_sleep_does_not_reset() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.jump(mins(2));
    assert_eq!(s.left(), Some(mins(13)));
}

#[test]
fn sleep_drops_snooze() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::Snooze);
    s.jump(mins(60));
    assert_eq!(s.left(), Some(mins(20)));
}

#[test]
fn timed_pause_expires_across_sleep() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.send(Command::Pause(Some(mins(60))));
    s.jump(mins(120));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(15))));
}

#[test]
fn timed_pause_lasts_exactly_that_long() {
    let mut s = Sim::new();
    s.send(Command::Pause(Some(mins(60))));
    s.run(mins(60) - secs(1));
    assert!(matches!(s.state(), State::Paused { .. }));
    s.run(secs(1));
    assert_eq!(s.state(), State::Working);
}

#[test]
fn pause_freezes_time() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.send(Command::Pause(None));
    assert_eq!(s.run(mins(30)), []);
    assert_eq!(s.state(), State::Paused { until: None });
    s.send(Command::Resume);
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(15))));
}

#[test]
fn pausing_a_warning_then_resuming_warns_again() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::Pause(None));
    s.run(mins(10));
    s.send(Command::Resume);
    assert_eq!(s.run(secs(11)), [(secs(1), WARN), (secs(11), START)]);
}

#[test]
fn long_break_replaces_short() {
    let mut s = Sim::with(long);
    let kinds: Vec<_> = (0..6).map(|_| s.next_break(Completed)).collect();
    assert_eq!(kinds, [Short, Short, Long, Short, Short, Long]);
}

#[test]
fn long_break_uses_its_own_length() {
    let mut s = Sim::with(long);
    s.next_break(Completed);
    s.next_break(Completed);
    let expected = [(secs(1190), Effect::Warn { kind: Long }), (mins(20), START_LONG)];
    assert_eq!(s.run(mins(20)), expected);
}

#[test]
fn skipped_long_break_or_absence_resets_long_count() {
    let mut s = Sim::with(long);
    s.next_break(Completed);
    s.next_break(Completed);
    assert_eq!(s.next_break(Skipped), Long);
    assert_eq!(s.next_break(Completed), Short);
    assert_eq!(s.next_break(Completed), Short);
    s.i.idle = mins(5);
    s.run(secs(1));
    s.i.idle = secs(0);
    assert_eq!(s.next_break(Completed), Short);
}

#[test]
fn snoozed_long_stays_long() {
    let mut s = Sim::with(long);
    s.next_break(Completed);
    s.next_break(Completed);
    assert_eq!(s.next_break(Snoozed), Long);
    assert_eq!(s.run(mins(5)).pop(), Some((mins(5), START_LONG)));
}

#[test]
fn off_hours_are_quiet() {
    let mut s = Sim::with(office_hours);
    s.i.local.minute = 8 * 60;
    assert_eq!(s.run(mins(60)), []);
    assert_eq!((s.state(), s.left()), (State::OffHours, None));
    assert_eq!(s.send(Command::TakeBreakNow), Some(START));
    s.send(Command::BreakEnded(Completed));
    assert_eq!(s.run(mins(60)), []);
    s.i.local.minute = 9 * 60;
    s.run(secs(1));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(20))));
}

#[test]
fn break_now_works_everywhere_but_in_a_break() {
    let mut s = Sim::new();
    s.i.fullscreen = true;
    assert_eq!(s.send(Command::TakeBreakNow), Some(START));
    assert_eq!(s.send(Command::TakeBreakNow), None);
    s.send(Command::BreakEnded(Completed));
    s.run(mins(25));
    assert_eq!(s.state(), State::Held);
    assert_eq!(s.send(Command::TakeBreakNow), Some(START));
    s.send(Command::BreakEnded(Completed));
    s.send(Command::Pause(None));
    assert_eq!(s.send(Command::TakeBreakNow), Some(START));
}

#[test]
fn nothing_interrupts_a_break() {
    let mut s = Sim::with(office_hours);
    s.run(mins(20));
    s.i.idle = mins(10);
    s.i.fullscreen = true;
    s.i.local.minute = 23 * 60;
    s.send(Command::Pause(None));
    assert_eq!(s.jump(mins(10)), None);
    assert_eq!(s.state(), State::Break { kind: Short });
}

#[test]
fn break_ended_outside_a_break_is_ignored() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.send(Command::BreakEnded(Completed));
    assert_eq!(s.left(), Some(mins(15)));
}

#[test]
fn shorter_interval_warns_now() {
    let mut s = Sim::new();
    s.run(mins(15));
    let settings = Settings { break_every: mins(10), ..only_breaks() };
    assert_eq!(s.send(Command::SetSettings(settings.into())), Some(WARN));
}

#[test]
fn longer_interval_keeps_progress() {
    let mut s = Sim::new();
    s.run(mins(15));
    let settings = Settings { break_every: mins(30), ..only_breaks() };
    assert_eq!(s.send(Command::SetSettings(settings.into())), None);
    assert_eq!(s.left(), Some(mins(15)));
}

#[test]
fn next_check_is_bounded() {
    let mut s = Sim::new();
    assert_eq!(s.engine.next_check(), secs(30));
    s.run(mins(20) - WARNING - secs(5));
    assert_eq!(s.engine.next_check(), secs(5));
    s.run(secs(5));
    assert_eq!(s.engine.next_check(), WARNING);
    s.i.fullscreen = true;
    s.run(secs(1));
    assert_eq!(s.engine.next_check(), secs(30));
}

#[test]
fn break_taken_while_paused_returns_to_pause() {
    let mut s = Sim::new();
    s.send(Command::Pause(None));
    s.send(Command::TakeBreakNow);
    s.send(Command::BreakEnded(Completed));
    assert_eq!(s.state(), State::Paused { until: None });
}

#[test]
fn pause_chosen_during_a_break_applies_afterwards() {
    let mut s = Sim::new();
    s.run(mins(20));
    s.send(Command::Pause(Some(mins(60))));
    assert_eq!(s.state(), State::Break { kind: Short });
    s.run(secs(20));
    s.send(Command::BreakEnded(Completed));
    assert!(matches!(s.state(), State::Paused { until: Some(_) }));
    assert_eq!(s.run(mins(59)), []);
    s.run(mins(1));
    assert_eq!(s.state(), State::Working);
}

#[test]
fn a_pause_can_be_undone_during_a_break() {
    for before in [true, false] {
        let mut s = Sim::new();
        if before {
            s.send(Command::Pause(None));
        }
        s.send(Command::TakeBreakNow);
        if !before {
            s.send(Command::Pause(None));
        }
        assert!(s.engine.is_paused());
        s.send(Command::Resume);
        assert!(!s.engine.is_paused());
        assert_eq!(s.state(), State::Break { kind: Short });
        s.send(Command::BreakEnded(Completed));
        assert_eq!(s.state(), State::Working);
    }
}

#[test]
fn chosen_app_freezes_the_countdown() {
    let mut s = Sim::new();
    s.run(mins(5));
    s.i.pause_app = true;
    s.i.idle = mins(20); // playing with a gamepad looks idle
    s.i.fullscreen = true;
    assert_eq!(s.run(mins(90)), []);
    assert_eq!((s.state(), s.left()), (State::AppPaused, None));
    s.i = Inputs { pause_app: false, idle: secs(0), fullscreen: false, ..s.i };
    s.run(secs(1));
    assert_eq!((s.state(), s.left()), (State::Working, Some(mins(15))));
}

#[test]
fn chosen_app_stops_a_break_that_is_about_to_start() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.run(secs(9));
    s.i.pause_app = true;
    assert_eq!(s.run(mins(5)), []);
    s.i.pause_app = false;
    assert_eq!(s.run(secs(12)), [(secs(2), WARN), (secs(12), START)]);
}

#[test]
fn chosen_app_keeps_a_snooze() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::Snooze);
    s.i.pause_app = true;
    s.run(mins(30));
    s.i.pause_app = false;
    s.run(secs(1));
    assert_eq!(s.left(), Some(mins(5)));
}

#[test]
fn chosen_app_does_not_block_breaks_by_hand_or_end_them() {
    let mut s = Sim::new();
    s.i.pause_app = true;
    s.run(mins(1));
    assert_eq!(s.send(Command::TakeBreakNow), Some(START));
    s.run(secs(20));
    assert_eq!(s.state(), State::Break { kind: Short });
    s.send(Command::BreakEnded(Completed));
    s.run(secs(1));
    assert_eq!(s.state(), State::AppPaused);
}

#[test]
fn sleep_and_working_hours_beat_a_chosen_app() {
    let mut s = Sim::with(office_hours);
    s.run(mins(15));
    s.i.pause_app = true;
    s.jump(mins(60));
    s.i.pause_app = false;
    s.run(secs(1));
    assert_eq!(s.left(), Some(mins(20)));
    s.i.pause_app = true;
    s.i.local.minute = 23 * 60;
    s.run(secs(1));
    assert_eq!(s.state(), State::OffHours);
}

#[test]
fn pausing_by_hand_beats_a_chosen_app() {
    let mut s = Sim::new();
    s.i.pause_app = true;
    s.run(secs(1));
    s.send(Command::Pause(None));
    s.i.pause_app = false;
    s.run(mins(1));
    assert_eq!(s.state(), State::Paused { until: None });
}

#[test]
fn a_longer_interval_calls_off_the_warning() {
    let mut s = Sim::new();
    s.run(mins(10));
    let every = |n| Command::SetSettings(Settings { break_every: mins(n), ..only_breaks() }.into());
    s.send(every(4));
    s.run(secs(2));
    assert!(matches!(s.state(), State::Warning { .. }));
    s.send(every(45));
    assert_eq!(s.run(mins(1)), []);
    assert_eq!(s.state(), State::Working);
}

#[test]
fn other_changes_do_not_call_off_the_warning() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.send(Command::SetSettings(Settings { sound: true, ..only_breaks() }.into()));
    assert_eq!(s.run(secs(12)).len(), 1);
}

#[test]
fn a_call_holds_the_break_until_it_ends() {
    let mut s = Sim::with(|c| c.hold_during_fullscreen = false);
    s.i.call = true;
    s.i.idle = mins(20); // listening without touching anything
    assert_eq!(s.run(mins(90)), []);
    assert_eq!(s.state(), State::Held);
    s.send(Command::SetSettings(Box::new(s.engine.settings().clone())));
    assert_eq!(s.state(), State::Held, "saving settings does not end it");
    (s.i.call, s.i.idle) = (false, secs(0));
    let start = secs(1) + COOLDOWN;
    assert_eq!(s.run(mins(1)), [(start, WARN), (start + WARNING, START)]);
}

#[test]
fn a_call_stops_a_break_that_is_about_to_start() {
    let mut s = Sim::new();
    s.run_to_warning();
    s.run(secs(9));
    s.i.call = true;
    assert_eq!(s.run(mins(5)), []);
    assert_eq!(s.state(), State::Held);
}

#[test]
fn a_call_only_has_to_be_known_near_a_break() {
    for call in [false, true] {
        let mut s = Sim::new();
        let (mut looks, mut effects) = (0, 0);
        for _ in 0..mins(60).as_secs() {
            let now = s.i.now + secs(1);
            let near = s.engine.break_is_near(now);
            looks += usize::from(near);
            s.i.call = call && near;
            effects += s.run(secs(1)).len();
            if let State::Break { .. } = s.state() {
                s.send(Command::BreakEnded(Completed));
            }
        }
        match call {
            false => assert_eq!((looks, effects), (6, 6), "at the warning and the start"),
            true => assert_eq!((s.state(), effects), (State::Held, 0)),
        }
    }
}

#[test]
fn do_not_disturb_holds_a_break_until_it_ends() {
    let mut s = Sim::with(|c| c.hold_during_fullscreen = false);
    s.i.quiet = true;
    assert_eq!(s.run(mins(40)), []);
    assert_eq!(s.state(), State::Held);
    s.send(Command::SetSettings(Box::new(s.engine.settings().clone())));
    assert_eq!(s.state(), State::Held, "saving settings does not end it");
    s.i.quiet = false;
    let start = secs(1) + COOLDOWN;
    assert_eq!(s.run(mins(1)), [(start, WARN), (start + WARNING, START)]);
}

#[test]
fn do_not_disturb_does_not_hide_that_nobody_is_there() {
    let mut s = Sim::new();
    s.i.quiet = true;
    s.i.idle = mins(5);
    s.run(secs(1));
    assert_eq!(s.state(), State::Away);
}

#[test]
fn watching_a_video_is_not_being_away() {
    let mut s = Sim::new();
    (s.i.watching, s.i.idle) = (true, mins(19));
    assert_eq!(s.run(mins(20)), [(mins(20) - WARNING, WARN), (mins(20), START)]);
}

#[test]
fn being_away_starts_once_the_video_ends() {
    let mut s = Sim::new();
    (s.i.watching, s.i.idle) = (true, mins(6));
    s.run(mins(6));
    s.i.watching = false;
    s.run(secs(1));
    assert_eq!(s.state(), State::Away);
}

#[test]
fn snoozing_the_same_break_can_be_limited() {
    let mut s = Sim::with(|c| c.snooze_limit = 2);
    let offered = |s: &mut Sim, wait| match s.run(wait).last() {
        Some((_, Effect::StartBreak { snooze, .. })) => *snooze,
        other => panic!("{other:?}"),
    };
    assert!(offered(&mut s, mins(20)));
    s.send(Command::BreakEnded(Snoozed));
    s.run(mins(5) - WARNING);
    assert!(s.engine.can_snooze());
    s.send(Command::Snooze); // from the tray counts too
    assert!(!offered(&mut s, mins(5)), "used up");
    s.send(Command::BreakEnded(Skipped));
    assert!(offered(&mut s, mins(20)), "the next break starts again");
}

#[test]
fn snoozing_from_the_tray_stops_at_the_limit() {
    let mut s = Sim::with(|c| c.snooze_limit = 1);
    s.run_to_warning();
    s.send(Command::Snooze);
    s.run(mins(5) - WARNING);
    assert!(!s.engine.can_snooze());
    s.send(Command::Snooze);
    assert!(matches!(s.state(), State::Warning { .. }));
    s.send(Command::Skip);
    assert_eq!(s.left(), Some(mins(20)));
}

#[test]
fn strict_mode_never_offers_snooze() {
    let mut s = Sim::with(|c| c.strict = true);
    assert!(!s.engine.can_snooze());
    let start = Effect::StartBreak { kind: Short, length: secs(20), strict: true, snooze: false };
    assert_eq!(s.run(mins(20)).last().unwrap().1, start);
}

fn nudges(seen: &[(Duration, Effect)], which: Nudge) -> Vec<u64> {
    let wanted = seen.iter().filter(|(_, e)| *e == Effect::Nudge(which));
    wanted.map(|(at, _)| at.as_secs() / 60).collect()
}

#[test]
fn small_reminders_come_between_breaks() {
    let mut s = Sim::with(|c| c.blink_reminders.enabled = true);
    let seen = s.run(mins(20));
    assert_eq!(nudges(&seen, Nudge::Blink), [5, 10, 15], "not together with the break");
    s.send(Command::BreakEnded(Completed));
    assert_eq!(nudges(&s.run(mins(9)), Nudge::Blink), [5], "a break counts as blinking");
}

#[test]
fn posture_is_counted_across_short_breaks() {
    let mut s = Sim::with(|c| c.posture_reminders.enabled = true);
    s.run(mins(20));
    s.send(Command::BreakEnded(Completed));
    assert_eq!(nudges(&s.run(mins(15)), Nudge::Posture), [10]);
}

#[test]
fn two_small_reminders_do_not_come_at_once() {
    let mut s = Sim::with(|c| {
        c.break_every = mins(60);
        c.posture_reminders.enabled = true;
        c.posture_reminders.every = mins(10);
        c.blink_reminders.enabled = true;
    });
    let seen = s.run(mins(12));
    assert_eq!(
        (nudges(&seen, Nudge::Posture), nudges(&seen, Nudge::Blink)),
        (vec![10], vec![5, 11])
    );
}

#[test]
fn small_reminders_wait_when_nobody_wants_them() {
    let waits: [fn(&mut Inputs); 4] =
        [|i| i.fullscreen = true, |i| i.quiet = true, |i| i.pause_app = true, |i| i.idle = mins(5)];
    for wait in waits {
        let mut s = Sim::with(|c| c.blink_reminders.enabled = true);
        s.run(secs(1));
        wait(&mut s.i);
        assert_eq!(nudges(&s.run(mins(9)), Nudge::Blink), []);
    }
}

#[test]
fn small_reminders_come_on_time_with_long_checks() {
    let mut s = Sim::with(|c| c.blink_reminders.enabled = true);
    let start = s.i.now;
    while s.i.now - start < mins(5) {
        s.jump(s.engine.next_check());
    }
    assert_eq!(s.i.now - start, mins(5));
}
