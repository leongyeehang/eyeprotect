# Eyeprotect Windows First Release Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Windows tray app that reminds people to rest their eyes (20-20-20 by default, adjustable) and uses less memory while waiting than Sane Break and Stretchly.

**Architecture:** A pure `core` crate holds the schedule and settings. A small background process feeds it time, idle and fullscreen readings and carries out its effects. Break screens run in a short-lived child process of the same executable, which reports back through its exit code.

**Tech Stack:** Rust stable (edition 2021, MSVC), `toml_edit`, `windows-sys`, `winit`, `softbuffer`, `ab_glyph`.

**Spec:** `docs/superpowers/specs/2026-12-22-eyeprotect-design.md`

**Scope:** spec build steps 1-4. Linux and macOS get separate plans after the Windows release.

## Global Constraints

- Defaults: break every 20 minutes for 20 seconds. Tray presets: 10/20/30/45/60 minutes; 20 s/30 s/1 min/2 min.
- Settings file ranges: interval 1-240 minutes; length 5 seconds-30 minutes.
- Warning 10 s; absence check every 30 s; away after 5 min; hold cooldown 30 s; snooze 5 min; strict exit hold 5 s; child killed 10 s after the break should end.
- Break style: full screen blur (default) or popup. Fade in 1.5 s, fade out 0.4 s, none when Windows animations are off. The screen copy stays in memory: never written to disk or logged.
- No network requests. No GPU or browser engine. No async runtime, `serde` or audio library.
- `crates/core` makes no system calls. Its tests and the whole workspace must build on Windows, Linux and macOS.
- Provisional footprint targets: 5 MB private memory waiting, under 0.1% CPU over 10 minutes, download under 5 MB. Not beating Sane Break on memory is a stop condition.
- Never claim the app treats or prevents eye strain.
- MIT licence. Do not push publicly until the user confirms the git author email.

## Review Focus

1. **Typing when the break appears:** a stray `S` or `Esc` must not dismiss it. Input is ignored for the first second (Task 5).
2. **Explorer restarts:** the tray icon must come back (Task 7).
3. **Settings saved with a typo:** the app keeps its last good settings, names the problem, and a tray toggle must not overwrite the broken file (Tasks 2 and 6).
4. **Fullscreen starts during the 10-second warning:** the break is held, not shown over the presentation (Task 3).
5. **A pause or snooze spans computer sleep:** a pause expires by real time; a snooze is dropped after a sleep of 5 minutes or more (Task 3).

## File Structure

| File | Responsibility |
|---|---|
| `crates/core/src/settings.rs` | Settings type, parsing, comment-preserving edits |
| `crates/core/src/hours.rs` | Working-hours check |
| `crates/core/src/engine.rs` | State machine |
| `crates/app/src/main.rs`, `cli.rs` | Mode selection and arguments |
| `crates/app/src/app.rs` | Connects engine, settings and system; portable |
| `crates/app/src/menu.rs` | Tray menu contents as data |
| `crates/app/src/settings_store.rs` | Reads and writes the settings file |
| `crates/app/src/break_screen/{mod,model,draw}.rs` | Windows and events, input rules, drawing |
| `crates/app/src/break_screen/{fade,blur,backdrop}.rs` | Fade timing, blur, screen copy and window opacity |
| `crates/app/src/platform/{mod,unsupported}.rs` | `System` trait, placeholder for other systems |
| `crates/app/src/platform/windows/{mod,tray,system,login}.rs` | Message loop, tray, checks, start at login |
| `scripts/measure-footprint.ps1` | Repeatable measurements |

---

### Task 1: Tools and footprint test

**Files:**
- Create: `scripts/measure-footprint.ps1`, `docs/footprint.md`, `.gitignore` (`/target`, `/spikes/*/target`), `.gitattributes` (`* text=auto eol=lf`)
- Create, then delete: `spikes/footprint/`

**Interfaces:**
- Produces: `measure-footprint.ps1 -ProcessName <string[]> [-SettleMinutes 5] [-Minutes 10]`, printing an object with `PrivateMB`, `WorkingSetMB`, `CpuPercent`, `ProcessCount`.

- [ ] **Step 1: Install tools.** `winget install -e --id Rustlang.Rustup`, then `winget install -e --id Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`. The user approves the Windows prompt. Verify in a new shell: `cargo --version` and `rustc -vV` (host ends in `-msvc`).
- [ ] **Step 2: Write the script.** Sample every 10 s, summing `PrivateMemorySize64` and `WorkingSet64` over every process with a given name; report medians. CPU is the change in total processor time divided by elapsed time and logical processor count. Fail with a clear message if no process matches or the set of process IDs changes mid-run.
- [ ] **Step 3: Check the script.** Run it on `explorer` with `-SettleMinutes 0 -Minutes 1`. Expected: one object with non-zero memory. Run it on `no-such-app`. Expected: the clear error.
- [ ] **Step 4: Build the throwaway app.** One executable: hidden window, `Shell_NotifyIconW` icon, 30 s timer calling `GetLastInputInfo`, and a "Break" menu item that starts itself with `--break-screen` (`winit` + `softbuffer`, solid colour, 5 s). Use this release profile, which Task 2 reuses:

```toml
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

- [ ] **Step 5: Measure.** Download the official portable builds of Sane Break and Stretchly into separate folders outside the repository. Run one app at a time with default settings, on the same machine, with no break shown during the 10-minute window; lengthen a rival's interval if needed and record that. Measure the throwaway app again after one break to confirm memory returns to its waiting level.
- [ ] **Step 6: Record** versions, Windows build, settings, method and results in `docs/footprint.md`.
- [ ] **Step 7: Decide.** If private memory is not below Sane Break's, **stop and take the numbers to the user.** If it is, report the numbers and continue.
- [ ] **Step 8: Delete `spikes/` and commit** the script, results and git files: `chore: add footprint measurements`.

### Task 2: Settings and working hours

**Files:**
- Create: `Cargo.toml` (workspace, release profile), `LICENSE`, `crates/core/Cargo.toml` (package `eyeprotect-core`), `crates/core/src/{lib,settings,hours}.rs`
- Test: inline `#[cfg(test)]` modules

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub break_every: Duration, pub break_length: Duration,
    pub hold_during_fullscreen: bool, pub strict: bool, pub sound: bool,
    pub break_style: BreakStyle,
    pub long_breaks: LongBreaks, pub working_hours: WorkingHours,
}
pub enum BreakStyle { Fullscreen, Popup } // Copy; default Fullscreen
pub struct LongBreaks { pub enabled: bool, pub after: Duration, pub length: Duration }
pub struct WorkingHours { pub enabled: bool, pub days: [bool; 7], pub start: u16, pub end: u16 } // Monday = 0; minutes from midnight
pub struct LocalTime { pub weekday: u8, pub minute: u16 }
pub enum Change { BreakEvery(Duration), BreakLength(Duration), HoldDuringFullscreen(bool), LongBreaks(bool), BreakStyle(BreakStyle) }
pub const DEFAULT_FILE: &str;
impl Settings { pub fn parse(text: &str) -> Result<Settings, SettingsError>; } // plus Default
pub fn apply_change(text: &str, change: &Change) -> Result<String, SettingsError>;
impl WorkingHours { pub fn contains(&self, t: LocalTime) -> bool; }
pub struct SettingsError(pub String);
```

`LongBreaks`, `WorkingHours`, `LocalTime`, `Change` and `SettingsError` also derive `Clone, Debug, PartialEq`; `LocalTime` derives `Copy`.

- [ ] **Step 1: Write `DEFAULT_FILE`**, with a one-line comment above each key giving its allowed values:

```toml
break_every_minutes = 20
break_length_seconds = 20
break_style = "fullscreen"    # or "popup"
hold_during_fullscreen = true
strict = false
sound = false

[long_breaks]
enabled = false
after_minutes = 60    # 10-480
length_minutes = 5    # 1-30

[working_hours]
enabled = false
days = ["mon", "tue", "wed", "thu", "fri"]
start = "09:00"
end = "17:30"
```

- [ ] **Step 2: Write failing tests:**

```rust
assert_eq!(Settings::parse(DEFAULT_FILE).unwrap(), Settings::default());   // default_file_matches_defaults
assert_eq!(Settings::parse("").unwrap(), Settings::default());             // missing_keys_use_defaults
// ranges_are_enforced: Ok for interval 1 and 240, length 5 and 1800; Err for 0, 241, 4, 1801
// errors_name_the_key: each message contains the key
for bad in ["break_every_minutes = 0", "break_every_minutes = \"x\"", "break_evry_minutes = 20"] {
    assert!(Settings::parse(bad).unwrap_err().0.contains("break_ev"));
}
assert!(Settings::parse("not toml [").is_err());                           // syntax_error_is_reported
// change_keeps_comments
let out = apply_change("# mine\nbreak_every_minutes = 20 # why\n", &Change::BreakEvery(mins(45))).unwrap();
assert_eq!(out, "# mine\nbreak_every_minutes = 45 # why\n");
// break_style: "popup" parses to Popup; "window" is Err naming break_style
// change_adds_missing_key: apply_change("", BreakLength(30 s)) parses back to 30 s
// change_refuses_broken_file: apply_change("not toml [", ..) is Err
```

Working-hours tests, Monday-Friday: 09:00-17:30 contains Monday 09:00, not Monday 17:30 or Saturday 10:00; 22:00-06:00 contains Friday 23:00 and Saturday 05:59 (the shift began Friday), not Monday 05:00; `start == end` means all day on selected days; `enabled: false` always contains.

- [ ] **Step 3: Run** `cargo test -p eyeprotect-core`. Expected: FAIL, items not defined.
- [ ] **Step 4: Implement** with `toml_edit::DocumentMut`. Unknown keys are errors, so typos are noticed.
- [ ] **Step 5: Run again.** Expected: PASS.
- [ ] **Step 6: Commit** `feat: add settings and working hours`.

### Task 3: Schedule engine

**Files:**
- Create: `crates/core/src/engine.rs`; Test: `crates/core/tests/engine.rs`

**Interfaces:**
- Consumes: Task 2's `Settings`, `LocalTime`.
- Produces:

```rust
#[derive(Clone, Copy)]
pub struct Inputs { pub now: Duration, pub idle: Duration, pub fullscreen: bool, pub local: LocalTime } // now keeps running during sleep
pub enum BreakKind { Short, Long }
pub enum Outcome { Completed, Skipped, Snoozed }
pub enum State {
    Working, Warning { until: Duration, kind: BreakKind }, Break { kind: BreakKind },
    Held, Cooldown { until: Duration }, Away, Paused { until: Option<Duration> }, OffHours,
}
pub enum Command { TakeBreakNow, Snooze, Skip, Pause(Option<Duration>), Resume, BreakEnded(Outcome), SetSettings(Settings) }
pub enum Effect { Warn { kind: BreakKind }, StartBreak { kind: BreakKind, length: Duration, strict: bool } }
impl Engine {
    pub fn new(settings: Settings, now: Duration) -> Engine;
    pub fn tick(&mut self, i: &Inputs) -> Option<Effect>;
    pub fn command(&mut self, c: Command, i: &Inputs) -> Option<Effect>;
    pub fn state(&self) -> State;
    pub fn settings(&self) -> &Settings;
    pub fn until_break(&self) -> Option<Duration>; // Working and Warning only
    pub fn next_check(&self) -> Duration;          // at most 30 s, sooner if a deadline is nearer
}
```

All enums derive `Clone, Debug, PartialEq`; all but `Command` also derive `Copy`.

**Rules the tests do not make obvious:**
- `worked` (since the last break) and `long_worked` grow by the time between ticks in Working, Warning, Held and Cooldown.
- The warning starts when 10 s remain, so the break lands on the interval. Its kind is Long if long breaks are on and `long_worked + 10 s >= after`, or if a long break was snoozed.
- Order on each tick: Break ignores everything except `BreakEnded`; then pause; then working hours; then a gap of 5 minutes or more since the last tick (sleep); then fullscreen hold; then idle; then the timer.
- Away ends at the first tick with idle under 5 minutes.
- `TakeBreakNow` works in every state except Break and ignores fullscreen.
- `Snooze` and `Skip` do nothing outside Warning, Held, Cooldown and Break. In strict mode they do nothing outside Break.
- `BreakEnded` carries the break screen's result and is always obeyed.
- Turning off fullscreen hold while Held starts the warning immediately.

- [ ] **Step 1: Write a test helper** `Sim` holding an `Engine` and `Inputs`. `run(d)` advances one second at a time, calling `tick`, and returns `Vec<(Duration, Effect)>` with times since the start.
- [ ] **Step 2: Write failing tests:**

| Test | Expected |
|---|---|
| `default_cycle` | `Warn` at 19:50; `StartBreak { Short, 20 s, strict: false }` at 20:00; after `BreakEnded(Completed)`, next `Warn` 19:50 later |
| `skip_during_warning_starts_fresh` | Working, `until_break()` = 20 min |
| `snooze_returns_in_five_minutes` | Next `StartBreak` 5 min later; repeats without limit |
| `skip_when_not_due_is_ignored` | `until_break()` unchanged |
| `strict_ignores_tray_skip` | Skip in Warning leads to `StartBreak { strict: true }` on time |
| `fullscreen_holds_break` | Held at 19:50, no effects; fullscreen ends, then `Warn` 30 s later |
| `fullscreen_during_warning_holds` | Fullscreen at 19:55 gives Held, no `StartBreak` |
| `fullscreen_again_in_cooldown_holds` | Back to Held |
| `hold_off_ignores_fullscreen` | Same as `default_cycle` |
| `idle_five_minutes_is_away` | Away; on input, `until_break()` = 20 min |
| `watching_fullscreen_is_not_away` | 10 min idle in fullscreen at minute 5: still Working, 5 min left |
| `sleep_resets` | `now` jumps 1 h: `until_break()` = 20 min, no effects |
| `short_sleep_does_not_reset` | `now` jumps 2 min: countdown continues |
| `sleep_drops_snooze` | Snooze, 1 h jump: `until_break()` = 20 min |
| `timed_pause_expires_across_sleep` | Pause 1 h at minute 5, jump 2 h: Working, 15 min left |
| `pause_freezes_time` | Pause at minute 5, resume 30 min later: 15 min left |
| `long_break_replaces_short` | Enabled, breaks completed: Short, Short, Long (5 min) |
| `long_count_resets` | After a completed or skipped Long, or Away: next is Short |
| `snoozed_long_stays_long` | Returns as Long after 5 min |
| `off_hours_are_quiet` | OffHours, no effects; entering hours gives 20 min; `TakeBreakNow` still works |
| `shorter_interval_warns_now` | 15 min worked, interval set to 10: `Warn` immediately |
| `longer_interval_keeps_progress` | 15 min worked, interval set to 30: 15 min left |
| `next_check_is_bounded` | 30 s when Working; 5 s when the warning is 5 s away |

- [ ] **Step 3: Run** `cargo test -p eyeprotect-core --test engine`. Expected: FAIL.
- [ ] **Step 4: Implement `Engine`.** Pausing discards an active warning but keeps `worked`. An expired pause does not also count its sleep gap as Away.
- [ ] **Step 5: Run again.** Expected: PASS.
- [ ] **Step 6: Commit** `feat: add break schedule engine`.

### Task 4: Automated checks on three systems

**Files:**
- Create: `.github/workflows/ci.yml`, `crates/app/Cargo.toml` (package and binary `eyeprotect`), `crates/app/src/main.rs`, `crates/app/src/platform/{mod,unsupported}.rs`

**Interfaces:**
- Produces:

```rust
pub trait System {
    fn now(&self) -> Duration;
    fn idle(&self) -> Duration;       // zero when unavailable
    fn fullscreen(&self) -> bool;     // false when unavailable
    fn local_time(&self) -> LocalTime;
    fn warn(&mut self, kind: BreakKind);
    fn play_sound(&mut self);
    fn start_break(&mut self, args: &BreakArgs) -> std::io::Result<()>;
    fn kill_break(&mut self);
    fn starts_at_login(&self) -> bool;
    fn set_start_at_login(&mut self, on: bool) -> std::io::Result<()>;
}
pub struct BreakArgs { pub length: Duration, pub kind: BreakKind, pub strict: bool, pub style: BreakStyle } // Clone, Debug, PartialEq
```

- [ ] **Step 1: Create the crate.** `main` calls `platform::run() -> std::process::ExitCode`. The `unsupported` version prints `eyeprotect does not support this system yet` and returns 1. Windows uses it until Task 7.
- [ ] **Step 2: Add CI** on push and pull request for `windows-latest`, `ubuntu-latest`, `macos-latest`: `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.
- [ ] **Step 3: Run the same three commands locally.** Expected: all pass. CI itself runs only once the user creates a GitHub repository.
- [ ] **Step 4: Commit** `ci: check all three systems`.

### Task 5: Break screen

**Files:**
- Create: `crates/app/src/cli.rs`, `crates/app/src/break_screen/{mod,model,draw,fade,blur,backdrop}.rs`, `crates/app/assets/Inter-Regular.ttf`, `crates/app/assets/Inter-LICENSE.txt` (SIL OFL)
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `BreakArgs`, `BreakKind`, `Outcome`.
- Produces:

```rust
pub enum Mode { Background, BreakScreen(BreakArgs), Version }
pub fn parse_args(args: impl Iterator<Item = String>) -> Result<Mode, String>;
pub fn to_args(b: &BreakArgs) -> Vec<String>; // --break-screen --seconds 20 --kind short --style fullscreen [--strict]
pub fn exit_code(o: Outcome) -> u8;           // Completed 0, Skipped 10, Snoozed 11
pub fn outcome_from_code(code: u32) -> Option<Outcome>;
pub fn run(args: BreakArgs) -> ExitCode;      // break_screen
// model.rs
pub enum Input { Escape { down: bool }, SnoozeKey, SnoozeClick, SkipClick, HoldButton { down: bool }, CloseRequested, FocusLost }
impl Model {
    pub fn new(args: &BreakArgs, now: Duration) -> Model;
    pub fn input(&mut self, i: Input, now: Duration) -> Option<Outcome>;
    pub fn tick(&mut self, now: Duration) -> Option<Outcome>;
    pub fn seconds_left(&self, now: Duration) -> u64; // rounds up
}
// fade.rs: opacity after `elapsed`, eased with smoothstep
pub fn fade_in(elapsed: Duration, animate: bool) -> u8;  // 0 to 255 over 1.5 s
pub fn fade_out(elapsed: Duration, animate: bool) -> u8; // 255 to 0 over 0.4 s
// blur.rs
pub struct Image { pub width: u32, pub height: u32, pub pixels: Vec<u32> }
pub fn blurred(src: &Image) -> Image; // quarter size, three box-blur passes, darkened 45%
// backdrop.rs; other systems return None, do nothing, and return false
pub fn capture(x: i32, y: i32, width: u32, height: u32) -> Option<Image>;
pub fn set_opacity(window: &winit::window::Window, alpha: u8);
pub fn animations_enabled() -> bool;
```

- [ ] **Step 1: Write failing tests:**
  - `args_round_trip`: `parse_args(to_args(&b))` gives `BreakScreen(b)`, short and strict long. Unknown flags and `--seconds 0` are errors.
  - `codes_round_trip`: all three outcomes; code 101 gives `None`.
  - `completes_on_time`: 20 s; `tick(19.9 s)` is `None`, `tick(20 s)` is `Completed`.
  - `early_input_is_ignored`: Escape, S and clicks at 0.9 s do nothing; at 1.1 s they give Skipped, Snoozed, and the matching click result.
  - `strict_needs_five_second_hold`: a tap does nothing; Escape held from 2 s gives Skipped at 7 s, not 6.9 s; same for `HoldButton`; releasing or `FocusLost` restarts the hold.
  - `key_repeat_does_not_restart_hold`: repeated `Escape { down: true }` still exits at 7 s.
  - `strict_ignores_snooze_and_close`; non-strict `CloseRequested` gives Skipped.
  - `fade_is_smooth`: `fade_in` is 0 at 0 s, 255 at 1.5 s and after, and never decreases in 16 ms steps nor jumps by more than 5; `fade_out` runs 255 to 0 by 0.4 s; with `animate: false`, `fade_in(0)` is 255 and `fade_out(0)` is 0.
  - `blur_softens_edges`: a half-black, half-white image gains in-between values at the edge; a flat image stays flat; 1x1 does not panic.
- [ ] **Step 2: Run** `cargo test -p eyeprotect`. Expected: FAIL.
- [ ] **Step 3: Implement `cli`, `model`, `fade` and `blur`.** Run again. Expected: PASS.
- [ ] **Step 4: Implement the windows.** Fullscreen style: copy each monitor with GDI `BitBlt` before any window is shown, blur it, then raise opacity through a layered window (`SetLayeredWindowAttributes`), redrawing nothing during the fade. The countdown runs from the start of the fade. On any outcome, fade out and then exit with its code. Popup style: one 360x180 (scaled) always-on-top card, 24 px inside the main monitor's bottom-right work area, shown without taking focus (`WS_EX_NOACTIVATE`), with no copy or blur. For fullscreen, one borderless, always-on-top window per monitor at that monitor's position and size; focus the primary. All share one `Model`. Redraw only when the displayed second, size or hold progress changes. If window creation fails, exit 1.
- [ ] **Step 5: Implement drawing**, `draw(buf: &mut [u32], width: u32, height: u32, scale: f32, view: &View)`, returning button rectangles for hit testing. The background is the blurred copy scaled up, or `#14201C` if there is none or for the popup; text `#DCE8E2`. Short copy: `Look at something 20 feet (6 m) away` / `Blink slowly`. Long copy: `Stand up and rest your eyes` / `Blink slowly`. Then the countdown and `Snooze (S)`, `Skip (Esc)`; strict shows only `Hold to exit`. Test that drawing at 1x1, 800x600 and 3840x2160 does not panic and that buttons lie inside the last two.
- [ ] **Step 6: Check by hand:** `cargo run -p eyeprotect -- --break-screen --seconds 8 --kind short`, then with `--strict`, and both again with `--style popup`. Confirm the blur arrives and clears smoothly without a flash, typing in another app continues while the popup shows, every monitor is covered, text is sharp, and each exit route returns the right `$LASTEXITCODE` (run through `Start-Process -Wait -PassThru`).
- [ ] **Step 7: Commit** `feat: add break screen`.

### Task 6: App logic, settings file and menu

**Files:**
- Create: `crates/app/src/{app,menu,settings_store}.rs`

**Interfaces:**
- Consumes: Tasks 2-5.
- Produces:

```rust
pub struct SettingsStore { /* path, last good settings, error */ }
impl SettingsStore {
    pub fn open(path: PathBuf) -> SettingsStore;  // writes DEFAULT_FILE if absent
    pub fn reload(&mut self) -> &Settings;
    pub fn change(&mut self, c: &Change) -> Result<&Settings, SettingsError>; // re-reads, edits, replaces atomically
    pub fn settings(&self) -> &Settings;
    pub fn error(&self) -> Option<&str>;
    pub fn path(&self) -> &Path;
}
pub enum Action { TakeBreak, Snooze, Skip, Change(Change), PauseHour, PauseUntilResumed, Resume, ToggleLogin, OpenSettings, Reload, Quit }
pub enum Item { Label(String), Button { text: String, action: Action, checked: bool }, Submenu { text: String, items: Vec<Item> }, Separator }
pub struct MenuView<'a> { pub state: State, pub until_break: Option<Duration>, pub settings: &'a Settings, pub error: Option<&'a str>, pub login: bool }
pub fn build(v: &MenuView) -> Vec<Item>;
pub enum Request { None, OpenFile(PathBuf), Quit }
impl<S: System> App<S> {
    pub fn new(system: S, store: SettingsStore) -> App<S>;
    pub fn tick(&mut self);
    pub fn action(&mut self, a: Action) -> Request;
    pub fn break_exited(&mut self, code: u32);
    pub fn menu(&self) -> Vec<Item>;
    pub fn status(&self) -> String;       // tray tooltip
    pub fn next_check(&self) -> Duration; // also considers the kill deadline
}
```

- [ ] **Step 1: Write failing tests** with a `FakeSystem` recording calls and unique temporary folders:
  - `first_run_writes_defaults`; `bad_reload_keeps_last_good` (error set, settings unchanged); `bad_file_at_start_uses_defaults`; `change_does_not_touch_broken_file` (file bytes identical, `Err` returned).
  - `menu_shows_default_frequency`: "Break every" has 10/20/30/45/60 with only 20 checked; "Break length" has 20 s/30 s/1 min/2 min with only 20 s checked.
  - `style_is_selectable`: "Break style" has `Full screen blur` (checked) and `Popup`; choosing Popup saves it and the next `start_break` has `style: Popup`.
  - `custom_value_is_shown`: 25 minutes adds a checked label `Custom (25 min)`, no preset checked.
  - `snooze_and_skip_only_when_due`: absent in Working and in strict mode; present in Warning, Held and Cooldown.
  - `menu_shows_error`: first item is `Settings problem: ` plus the message.
  - `picking_frequency_saves_and_applies`: file and `until_break` both change.
  - `break_uses_child`: after 20 min, `start_break` is called once with 20 s; exit code 11 leads to a second 5 min later; code 101 counts as completed.
  - `stuck_break_is_killed`: `kill_break` is called 30 s after a 20 s break starts, once, and Working resumes even if no exit is reported.
  - `failed_start_does_not_stick`: `start_break` returning `Err` counts as completed.
  - `sound_plays_only_when_enabled`: at completed breaks only.
  - `quit_kills_break`.
- [ ] **Step 2: Run** `cargo test -p eyeprotect`. Expected: FAIL.
- [ ] **Step 3: Implement.** Labels: `Next break in 12 min` (rounded up), `Break starting`, `Held: fullscreen app`, `Away`, `Paused`, `Outside working hours`. A late exit from a killed child is ignored. Log unexpected codes to `eyeprotect.log` beside the settings file, truncated at 64 KB.
- [ ] **Step 4: Run again.** Expected: PASS.
- [ ] **Step 5: Commit** `feat: connect schedule, settings and menu`.

### Task 7: Windows background app

**Files:**
- Create: `crates/app/src/platform/windows/{mod,tray,system,login}.rs`
- Modify: `crates/app/src/platform/mod.rs`, `crates/app/src/main.rs` (`windows_subsystem = "windows"`)

**Interfaces:**
- Consumes: `System`, `App`, `Item`, `Action`, `to_args`.
- Produces: `platform::run()` for Windows; `icon_rgba(size: u32, dimmed: bool) -> Vec<u8>`; `is_hold_state(q: i32) -> bool`; `idle_from(tick_now: u32, last_input: u32) -> Duration`.

- [ ] **Step 1: Write failing tests:** `idle_survives_tick_wraparound` (`idle_from(5, u32::MAX - 4)` is 10 ms); `hold_states` (`QUNS_BUSY`, `QUNS_RUNNING_D3D_FULL_SCREEN` and `QUNS_PRESENTATION_MODE` are true, the other four false); `icon_has_right_size` (`size * size * 4` bytes, dimmed differs); `login_command_is_quoted` (path with spaces stays in quotes).
- [ ] **Step 2: Implement the checks.** `GetTickCount64` for `now`, `GetLastInputInfo`, `SHQueryUserNotificationState`, `GetLocalTime`, `MessageBeep`. Start at login uses value `eyeprotect` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Settings live at `%APPDATA%\eyeprotect\settings.toml`.
- [ ] **Step 3: Implement the message loop.** Hidden top-level window; one `SetTimer`, reset to `next_check()` after every event. Watch the child with `RegisterWaitForSingleObject`, posting a message to the window. Tick once on `PBT_APMRESUMEAUTOMATIC`. Re-add the icon on `TaskbarCreated`.
- [ ] **Step 4: Implement the tray.** Left or right click opens the menu built from `App::menu()`. The warning is a tray notification: `Eye break in 10 seconds`, or `Long break in 10 seconds`. The icon is dimmed in Held, Away, Paused and OffHours. "Open settings" runs `notepad.exe` with the file.
- [ ] **Step 5: Allow one copy** with mutex `Local\eyeprotect-single-instance`. A second copy shows `eyeprotect is already running. Look for the eye icon in the tray.` and exits.
- [ ] **Step 6: Run** the three commands from Task 4. Expected: PASS.
- [ ] **Step 7: Check by hand** with `break_every_minutes = 1` and `break_length_seconds = 5`: every tray item; frequency change; both break styles; Windows animations off; snooze; skip; strict exits; F11 in a browser and a PowerPoint show; 5 minutes away; sleep and wake; child killed in Task Manager; Explorer restarted; two monitors; start at login after signing out and in; a typo in the settings file. Record results in `docs/windows-checklist.md`; mark anything not checked as not checked.
- [ ] **Step 8: Commit** `feat: add Windows tray app`.

### Task 8: Measure and prepare the release

**Files:**
- Create: `README.md`, `.github/workflows/release.yml`
- Modify: `docs/footprint.md`

- [ ] **Step 1: Measure the finished app** with Task 1's method and add the results. If it no longer beats Sane Break on memory, stop and report.
- [ ] **Step 2: Write the README:** what it does, a measurement table linking to the method, install steps including the unsigned-app warning, settings, known Windows limits (including windowed video counting as away), Linux/macOS status "planned", privacy ("makes no network requests"), and health wording: "Follows the common 20-20-20 advice. Evidence for 20-second breaks is mixed; this is not medical advice."
- [ ] **Step 3: Add the release workflow.** On tags matching `v*`: run the checks, `cargo build --release --locked -p eyeprotect`, zip `eyeprotect.exe`, `README.md`, `LICENSE` and `Inter-LICENSE.txt` as `eyeprotect-windows-x64.zip`, add a SHA-256 file, and create a **draft** GitHub release.
- [ ] **Step 4: Build that zip locally.** Confirm it is under 5 MB and the extracted app runs.
- [ ] **Step 5: Commit** `docs: prepare first Windows release`.
- [ ] **Step 6: Hand over.** The user uses it for daily work before release, confirms the public author email, and creates the GitHub repository. Do not push or publish without their go-ahead.
