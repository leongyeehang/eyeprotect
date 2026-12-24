# macOS first version: implementation plan

> **For agentic workers:** use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** eyeprotect runs on macOS with the same schedule, menu and break screen as on Windows.

**Architecture:** `platform/macos` implements the existing `System` trait and an AppKit event loop with one timer and one status item. Breaks and notes stay short-lived child processes. Window effects go beside the Windows ones in `break_screen/backdrop.rs`.

**Tech stack:** Rust, the `objc2` 0.5 family that winit already uses, `libc`.

**Spec:** `docs/superpowers/specs/2026-12-25-macos-design.md`

## Global constraints

- Windows behaviour must not change. `cargo fmt --check`, `clippy -D warnings` and all tests pass.
- No permission prompts, no network requests, no copy of the screen.
- Settings: `~/Library/Application Support/eyeprotect/settings.toml`. Login: `~/Library/LaunchAgents/io.github.leongyeehang.eyeprotect.plist`.

## Review focus

- The Mac sleeps past a break: the clock must include time asleep.
- The program's path has spaces or `&`: the login file must still be valid.
- Many notes over a day: closed helpers must not pile up as zombie processes.
- A maximised window is not fullscreen, also on screens with a notch.
- The settings file is edited badly: the old settings stay and the menu shows the problem.

## Tasks

### Task 1: shared parts
Files: create `src/icon.rs`; modify `platform/windows/tray.rs`, `platform/mod.rs`, `platform/unsupported.rs`, `app.rs`, `core/src/settings.rs` (texts), `Cargo.toml`.
- [x] Move `icon_rgba(size: u32, dimmed: bool) -> Vec<u8>` and its test to `icon.rs`.
- [x] Test, then add `App::warning_left(&self) -> Option<Duration>`: time to the break during a warning, nothing otherwise or when that reminder text is empty.
- [x] Texts shown on every system no longer say "Windows".

### Task 2: answers from macOS
Files: create `platform/macos/system.rs`, `platform/macos/login.rs`.
- [x] Test, then write `covers(window, screen, notch, menu_bar) -> bool`, `local_time_from(tm_wday, hour, minute)`, `login::plist(exe: &Path) -> String` (escaped).
- [x] `MacSystem` implements `System`; `take_exit(&mut self) -> Option<u32>`, and `tidy(&mut self)` collects closed helpers.

### Task 3: background app
Files: create `platform/macos/mod.rs`, `platform/macos/tray.rs`.
- [x] One copy per user through a locked file. Timer in the common run loop modes, at most 30 s, 1 s during a warning, 250 ms during a break. Wake notification checks at once.
- [x] Status item with the eye, countdown text, and a menu built from `menu::Item` when it opens.
- [x] Reload when the settings file's modification time changes.

### Task 4: break screen
Files: modify `break_screen/mod.rs`, `break_screen/backdrop.rs`.
- [x] `backdrop::event_loop(take_focus: bool)`; the macOS `imp` with opacity, exact placing, every Space, above the menu bar, rounded corners, click-through and work area.

### Task 5: try it on this Mac, then document
- [x] Run with a 1-minute interval and 5-second break: warning, break, skip, snooze, popup, notes, fullscreen hold, start at login, killed break screen. Measure memory and processor use.
- [x] README and `docs/macos-checklist.md`, stating what was and was not tested.
