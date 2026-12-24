# Eye-break reminder: design

Working name: `eyeprotect`. Items marked **(my call)** were not chosen by the user and can be changed.

## Context

The user wants an app that reminds them to rest their eyes, uses as few resources as possible, and runs on Windows, macOS and Linux. It will be shared as open source with a technical audience. Sane Break (Qt) and Stretchly (Electron) already cover the general need, so this app's reason to exist is the **smallest footprint, backed by measurements anyone can repeat**. That rule settles later trade-offs.

The project folder is empty and is not yet a git repository.

## Goals and limits

**Goals**
- Work with no setup: a 20-second break every 20 minutes, looking 20 feet (6 m) away.
- Let people change the frequency in two clicks.
- Use less memory while waiting than Sane Break and Stretchly on the same machine.
- Make no network requests of any kind.

**Not in version 1:** blue-light filter, accounts, sync, webcam tracking, statistics, camera/microphone call detection, settings window, themes, translations, update checks, app stores, paid signing.

**Failure looks like:** losing the footprint comparison, trapping someone behind a break screen, or interrupting a presentation where the system lets us detect it.

**Health wording:** the README says the app follows common advice. It must not claim to treat or prevent eye strain, because the evidence for 20-second breaks is mixed.

## Approaches considered

| Approach | Trade-off |
|---|---|
| **A. Rust background app + short-lived break screen (chosen by the user)** | Nothing visual stays loaded while waiting; plain look and more per-system code |
| B. Qt in C++ | Most proven; Qt stays loaded, and it is Sane Break's foundation |
| C. Tauri | Easiest attractive screens; starts a browser engine for each break |

## Behaviour

| State | What happens |
|---|---|
| Working | Counts toward the next break. Checks for absence every 30 seconds (**my call**) |
| Warning | 10 seconds before a break: notification on Windows/Linux, countdown beside the menu bar icon on macOS (**my call**, avoids a permission prompt) |
| Break | Break screen on every monitor, then a fresh 20 minutes |
| Held | Break is due but a fullscreen app or presentation is active. Tray shows "Held". Once it ends, wait 30 seconds, then warn |
| Away | No input for 5 minutes, or the computer slept that long. Fresh 20 minutes on return |
| Paused | From the tray: 1 hour, or until resumed |

- **Frequency (user's request):** people choose how often breaks come; the default is 20-20-20. The tray offers every 10, **20**, 30, 45 or 60 minutes, and a break length of **20 seconds**, 30 seconds, 1 minute or 2 minutes (**preset values are my call**). The settings file accepts any interval from 1 to 240 minutes and any length from 5 seconds to 30 minutes; a custom value shows as "Custom" in the menu. Changing the interval keeps the time already worked: if the new interval has already passed, the warning starts right away. A new length applies from the next break.
- **Break style (user's request):** chosen in the tray. **Full screen blur** (default, **my call**) covers every monitor. **Popup** shows a small card in the bottom-right corner of the main monitor; it does not blur anything, block work or take keyboard focus, so its buttons are mouse-only.
- **Smooth blur (user's request):** the screen blurs gradually over 1.5 seconds and clears over 0.4 seconds; the popup fades the same way (**timings are my call**). Both also fade when the system's animation setting is off, because a soft fade is not movement (**changed 2026-12-23**: they used to appear at once, which felt abrupt). The blurred picture is a still copy of the screen, held only in memory and never saved. If the screen cannot be copied, the break fades to a plain dark background instead.
- **Snooze:** 5 minutes, no limit. **Skip:** starts a fresh 20 minutes. Both work during the warning (tray menu; also notification buttons on Linux) and the break.
- **Strict mode (off):** hides Snooze and Skip. Holding Esc, or holding the mouse on a small "Hold to exit" button, for 5 seconds always exits. The mouse route matters because the window may not have keyboard focus on GNOME Wayland (**my call**).
- **Long breaks (off):** 5 minutes, replacing the short break once 60 minutes of work have passed. Finishing or skipping a long break, or being Away, resets that count. Short breaks do not reset it, Pause freezes it, and a snoozed long break returns after 5 minutes (**my call**).
- **Held beats Away (my call):** while fullscreen hold applies, lack of input does not count as absence, because the person is probably watching or presenting. Computer sleep always counts as Away. With hold turned off, the normal 5-minute rule applies.
- **Working hours (off):** days plus start/end time; outside them no breaks occur.
- **Sound (off):** the system's own sound at break end; no audio library.
- **Fullscreen hold (on):** one-click tray toggle, because people who code in fullscreen would otherwise never get a break.
- **Start at login (off, my call):** tray toggle and settings tick, so the app never adds itself silently.

```
Break screen                         Tray menu
+--------------------------------+   Next break in 12 min
|                                |   Take a break now
|   Look at something far away   |   Snooze / Skip (when due)
|      Blink slowly              |   Break every  > 10 / *20* / 30 / 45 / 60 min
|            14                  |   Break length > *20 s* / 30 s / 1 min / 2 min
|     (blurred desktop behind)   |   Break style  > *Full screen blur* / Popup
|                                |   Pause  > 1 hour / Until resumed
|   Snooze (S)      Skip (Esc)   |   [x] Hold during fullscreen
+--------------------------------+   [ ] Long breaks
                                     [ ] Start at login
                                     Open settings / Reload / Quit
```

## Additions, 2026-12-23

Mockup: `docs/design/mockups.html`. These replace anything above that conflicts, including "no settings window".

- **Look (chosen by the user): Blink along.** Dark blue tint over the blurred desktop, a large eye that closes slowly every 5 seconds, then the two lines, "14 seconds left" and the buttons. The popup matches, with a small eye. If Windows animations are off, the eye stays open. Only the eye is redrawn while it moves (**my call**, to limit processor use on large screens). Font: Atkinson Hyperlegible Next (**my call**; made for readability, open licence).
- **Pause while I use certain apps (user's request, off by default):** while a ticked app is in front, the countdown freezes and the tray shows "Paused: Zoom". It continues once another app is in front. Checked with the existing 30-second check and again just before each warning and break. When the feature is off or no app is ticked, the check does not run. A break taken by hand still works.
- **Choosing apps:** the settings window lists apps with an open window by their normal names, plus ticked apps that are not open. **Add another app…** opens the Windows file picker for a program or shortcut. Any number can be ticked. Apps are remembered by program file name, so an update that moves the app does not lose it (**my call**).
- **Exact timing (user's request):** any whole minute from 1 to 240 and any second from 5 to 1800 in a number box. Sliders cover the common range, up to 120 minutes and 300 seconds (**my call**). The tray keeps a short "Break every" list in 5-minute steps up to 60.
- **Own words (user's request):** both break lines, separately for short and long breaks, and the 10-second reminder. Long text wraps, then shrinks to fit. Characters missing from the built-in font use a Windows font, loaded only during the break.
- **Settings window:** a separate process that exists only while open, built from standard Windows controls. It saves changes to the same settings file as they are made, and the background app picks them up at once. The file can still be edited by hand.
- **Tray menu:** status, take a break, snooze/skip when due, pause, break every, settings, quit. A settings problem still shows at the top.
- **The tray menu is a helper process too (my call):** the first menu made Windows load about 3.5 MB into the background app for good (1.35 to 4.9 MB). In its own process that memory is given back.
- **Footprint limit:** measured with the feature off, with apps ticked, and after opening the tray menu. Above 2 MB private memory or noticeable processor use, tell the user before keeping it.

## Structure

One executable with two modes, in a Rust workspace:

- `crates/core`: state machine, schedule and settings. No system calls; time, idle seconds and fullscreen status are inputs, so all behaviour is unit-testable.
- `crates/app`: the background app, with one module per system (`windows`, `macos`, `linux`) behind a small shared interface: tray, idle time, fullscreen check, warning, sound, start at login.
- `crates/app/src/break_screen`: runs as `eyeprotect --break-screen`. Uses `winit` for windows, software drawing and a small embedded font; no GPU or browser engine.

The background app starts the break screen as a child process and reads its exit code: completed, skipped or snoozed. Any other code is logged and treated as completed. If the child outlives the break by 10 seconds it is killed, so nobody gets trapped. Only one background app runs per user.

**Settings:** a commented TOML file in the system's normal config folder. Tray toggles preserve comments. An invalid file never stops the app: it keeps the last good settings (or defaults) and shows the error in the tray menu.

### Per-system checks

| | Idle time | Fullscreen | Tray |
|---|---|---|---|
| Windows | `GetLastInputInfo` | `SHQueryUserNotificationState` | `Shell_NotifyIcon` |
| macOS | `CGEventSource` seconds since last event | Front window covers its screen | `NSStatusItem` |
| Linux X11 | XScreenSaver extension | Active window's fullscreen state | StatusNotifierItem |
| Linux GNOME Wayland | Mutter `IdleMonitor` over D-Bus | Not available | StatusNotifierItem, needs an extension |
| Other Wayland | `ext-idle-notify-v1` | Not available in version 1 | StatusNotifierItem |

If a check is unavailable, the app behaves as if the person is present and nothing is fullscreen.

### Known limits to document
- On Linux Wayland and macOS, copying the screen is restricted or needs permission, so those versions start with the plain dark fade.
- The blurred background is a still picture, so a video behind it appears frozen until the break ends.
- On Wayland, breaks use an ordinary fullscreen window, which may not take focus on GNOME. A notification is sent at break start too.
- On Wayland, fullscreen hold does not work; use Pause.
- With no tray available, breaks still run, the app sends one explanatory notification, and `SIGHUP` reloads settings.
- Reading or watching a windowed video for 5 minutes without input counts as being away.

## Build order

1. **Footprint test (Windows).** A throwaway version with only a timer, tray icon and break screen. Measure it beside Sane Break and Stretchly. Provisional targets, not yet tested: 5 MB private memory while waiting, under 0.1% CPU over 10 minutes, download under 5 MB. **Stop and revisit the approach if it does not beat Sane Break on memory.**
2. **Core** behaviour and settings, test-first.
3. **Windows** complete and used daily.
4. **First release: Windows only**, as a zip built by GitHub Actions. README has measurements, method, known limits and the unsigned-app warning.
5. **Linux, experimental:** X11 first, then Wayland; tar.gz and .deb. A virtual machine on this PC can cover basic checks.
6. **macOS, experimental:** app zip, checked by GitHub volunteers.

The user can only test on Windows. The shared code is kept compiling and its core tests passing on all three systems from step 2, so later ports do not force a redesign. Linux and macOS stay labelled **experimental** until someone runs the by-hand checks below on a real desktop; a successful automated build is not enough.

MIT licence (**my call**). Before the first public push, check the git author email, since commits publish it and the current account uses a work address.

## Checking it works

- **Automated:** `cargo test`, `cargo clippy` and `cargo fmt --check` on all three systems. Core tests use a fake clock and cover every state change, sleep/wake, long breaks, working hours across midnight and invalid settings.
- **By hand, per system:** run with a 1-minute interval and 5-second break. Check two monitors, snooze, skip, strict-mode exit, fullscreen hold, going away, sleep/wake, a killed break screen and start at login.
- **Footprint:** a script in `scripts/` records memory and CPU for 10 minutes after a 5-minute settle, using the same method for all three apps.

## After approval

1. Create the git repository and save this design as `docs/superpowers/specs/2026-12-22-eyeprotect-design.md`.
2. Write the detailed step-by-step build plan using the writing-plans skill.
3. Install the missing build tools: this machine has git, but not Rust or the Microsoft C++ build tools that Rust uses on Windows (a download of several GB). Then start with the footprint test.

## Additions, 2026-12-23: version 0.2.0

The pages of the settings window and what is on them were approved by the user in `docs/design/settings.html`. The look was redesigned afterwards at their request, because it was hard to read: rows in cards, names on the left and values on the right, explanations in smaller grey text, and switches instead of tick boxes. `settings_layout.rs` is the current layout, not the mockup.

- **Calls (off by default, user's decision):** a due break is held until the call ends. The countdown keeps running. A helper process looks for a program that records through Windows audio, only shortly before a break or small reminder and when the user seems to be away. Windows' own list of microphone users is not updated for desktop apps on current builds, so it is not used. The camera is not checked.
- **Videos (off, user's decision):** not counted as away while the display is kept on and a player reports that it is playing. Asked after 5 minutes without input, then every 5 minutes.
- **Do Not Disturb (off):** holds a due break. Uses an undocumented Windows state, and counts as off if that is missing.
- **Snooze limit and shortcuts (off), blink and posture reminders (on since 0.3.0, every 3 and 30 minutes, user's request):** the blink note shows the eye for 6 seconds, the posture note a person sitting upright for 10. Small reminders keep a minute away from breaks and never take clicks or focus. A refused shortcut shows in the tray menu.
- **Own picture:** a smaller copy is kept next to the settings, so breaks stay light and the original may move. It is darkened so that text stays readable on any picture. A missing picture falls back to the blur.
- **Own sound:** played by a helper process, because the sound libraries would stay in the background app.
- **Exercises (off):** five steps that share a long break equally. Only the iris is repainted while it moves.
- **History (off):** one line per break in `history.csv`, only on the PC, limited to about 1 MB.
- **Terminal commands and scripts:** commands travel to the background app as window messages. Scripts run through `cmd`, and the app does not wait for them.
- **Later (user's decision):** phone and settings sync.

## Additions, 2026-12-23: installer and updates

- **Installer (user's request):** `eyeprotect-setup.exe`, built with Inno Setup (**my call**: free, widely used, already on GitHub's build machines). Installs for the current user only, so it never needs an administrator. Two ticks: start at sign-in and check for updates, both on for a new installation. Adds the Start menu entry and the Installed apps entry. The zip stays.
- **Updates (user's request):** on by default and can be turned off in the installer, the settings window and the file (`check_for_updates`). **Check for updates** in the tray menu works either way. This replaces the earlier rule of no network requests.
- **How it checks:** a minute after starting, then daily, or an hour after a failure. Never while something is fullscreen, a chosen app is in front, or a break is showing. A helper process asks `github.com/.../releases/latest` where it leads and reads the version from that address. The background app gets the answer as an exit code, so it never loads anything for the network.
- **One click:** clicking the notification, or **Update to x.y.z** in the menu, downloads that version's installer and its `.sha256` over HTTPS, compares them, and runs the installer silently. It closes the app, replaces it, keeps all choices and starts it again. If anything fails, the old version starts again and the user is told.
- **Copies from the zip** only open the download page, because they can be in any folder.
- **Limit:** the checksum comes from the same place as the installer, so it catches damage, not someone who has taken over the GitHub account. Protection against that needs a signing key kept outside GitHub.
