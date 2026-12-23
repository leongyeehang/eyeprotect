# Look, Settings Window and App Pausing Implementation Plan

**Spec:** `docs/superpowers/specs/2026-12-22-eyeprotect-design.md`, section "Additions, 2026-12-23". Global constraints of `2026-12-22-windows-first-release.md` still apply. No commits until the user gives a git email. Nothing is shown on the user's screen without asking; visual checks run on a separate, invisible Windows desktop.

## Task A: Core rules
- `Settings` gains `messages: Messages { short_title, short_text, short_reminder, long_title, long_text, long_reminder }` (`[messages]`, up to 120 characters, one line) and `pause_for_apps: PauseForApps { enabled, apps }` (`[pause_for_apps]`, program file names).
- `Change` covers every value the settings window edits.
- `Inputs.pause_app: bool`, `State::AppPaused`: freezes the countdown, beats Held and Away, loses to working hours and sleep reset, never interrupts a break.

## Task B: App logic and menu
- `System::front_app() -> Option<PathBuf>`, called only when the feature is on and at least one app is ticked. `System::app_title(&Path) -> String`. `warn(&str)`. `BreakArgs` gains `title` and `text`.
- Menu: status, take a break, snooze/skip when due, pause, break every (5-60 in fives), settings, quit.

## Task C: Break screen
- Atkinson Hyperlegible Next; fallback Windows fonts loaded only for missing characters; wrap, then shrink.
- Eye with a 5 s blink; redraw only the changed area.

## Task D: Settings window
- `eyeprotect --settings`: own process, standard controls, two columns, keyboard usable, follows display scaling. Saves through `SettingsStore::change`, then tells the background window to reload.
- Open apps by normal name, ticked apps that are closed, "Add another app…".

## Task E: Measure, review, package
- Memory with the feature off, on, and after opening the menu. Independent review. README and checklist updates. Zip.

## Review Focus
1. A hand-edited settings file from before this change still loads, and the window adds the new sections to it.
2. Settings changed in the tray while the window is open are not overwritten by stale values.
3. A break is due in the same moment a ticked app comes to the front: no break appears.
4. Own words with Chinese, very long words, quotes, or nothing at all.
5. The app list survives a ticked app being closed, updated or uninstalled.
