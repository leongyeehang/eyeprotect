# macOS, first version: design

Approved by the user on 2026-12-25, who asked for it to be similar to Windows. Adds to `2026-12-22-eyeprotect-design.md`, which still applies where this says nothing. Items marked **(my call)** were not chosen by the user.

## Goal

The same schedule, break screen, menu and settings file as on Windows, with a macOS layer in `crates/app/src/platform/macos`. It stays **experimental** until the by-hand checks pass on a real Mac.

## What it does

- **Menu bar:** the eye icon, dimmed while breaks are not counting down, and the same menu as Windows without **Check for updates**.
- **Settings:** the menu entry opens the settings file in the text editor. Edits are picked up within 30 seconds, and when the menu opens. The file is `~/Library/Application Support/eyeprotect/settings.toml`.
- **Warning:** a countdown beside the icon for the 10 seconds before a break. No notification, so no permission.
- **Breaks:** a plain dark fade on every monitor, also over fullscreen apps. The popup style works too. The screen is never copied.
- **Blink and posture notes:** in the bottom-right corner. They never take clicks or focus.
- **Start at login:** `~/Library/LaunchAgents/io.github.leongyeehang.eyeprotect.plist`. It names the program's path, so moving the program turns it off.
- **Needed by the schedule:** idle time, time asleep, waiting for fullscreen apps, one copy per user.
- **Easy, so included (my call):** the system sound at the end of a break, and the user's scripts, run with `/bin/sh -c`.

## Not in this version

Calls, videos, Do Not Disturb, chosen apps, shortcuts, own picture, own sound file, terminal commands, updates, an app bundle or zip, and signing. Their settings are accepted and do nothing.

## Approaches

| Approach | Trade-off |
|---|---|
| **AppKit through `objc2` (chosen)** | The break screen already uses these libraries; more code of our own |
| A tray library | Less code; more dependencies, and it still needs AppKit for the rest |
| A separate Swift app | Most native; repeats the logic in a second language |

## Constraints

- The menu runs in the background app, because a macOS menu belongs to the process that owns the icon. Memory will be higher than on Windows. Measure it and report it.
- Window effects go in `break_screen/backdrop.rs`, where the Windows ones are.
- Windows behaviour must not change.
- Only one monitor is available for testing.

## Addition, 2026-12-25: settings window

Asked for by the user after the first version. Replaces "the menu entry opens the settings file".

- A separate process, `eyeprotect --settings`, that exists only while the window is open, as on Windows. Built from standard AppKit controls, so it follows light and dark mode.
- Pages: Breaks, Limits, Reminders, Words, History, General. Only settings that work on macOS are shown (**my call**). The words of the reminder before a break are left out, because the menu bar counts down instead.
- It saves to the same file and tells the background app with a distributed notification, so changes take effect at once.
