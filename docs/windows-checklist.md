# Windows checks by hand

"Hidden desktop" means a scripted check on a separate, invisible Windows desktop, not one done by a person.

Set `break_every_minutes = 1` and `break_length_seconds = 5` in the settings file first. For the "away" check, use `break_every_minutes = 10`, because a break that takes keyboard focus counts as input.

| Check | Result |
|---|---|
| Blur fades in smoothly and covers the screen | Passed 2026-12-23 (one 4K monitor) |
| Typing as the break appears does not dismiss it | Passed 2026-12-23 |
| Skip with Esc and with the mouse | Passed 2026-12-23 |
| Popup appears bottom-right without taking focus; Snooze works | Passed 2026-12-23 |
| New look: blinking eye, countdown and words are clear over a real blurred screen | Not checked |
| Strict break: holding Esc exits | Passed 2026-12-23, hidden desktop |
| Strict break: holding the mouse on the button exits | Not checked |
| Popup in strict mode | Not checked |
| Every tray menu item | Not checked |
| Warning notification 10 seconds before | Not checked |
| Changing the frequency from the tray | Not checked |
| Settings window: typing, slider, ticks, second copy, closing | Passed 2026-12-23, hidden desktop |
| Settings window: moving through it with Tab, and with a screen reader | Not checked |
| Add another app, with a shortcut | Not checked |
| Countdown pauses while a chosen app is in front, and continues afterwards | Not checked |
| Own words in the warning and on the break | Not checked |
| Held during F11 in a browser and a PowerPoint show | Not checked |
| Away after 5 minutes without input | Not checked |
| Sleep and wake | Not checked |
| Break screen ended in Task Manager | Not checked |
| Icon returns after Explorer restarts | Not checked |
| Two monitors, including different scaling | Not checked |
| Buttons work with touch or pen | Not checked |
| Start at login, after signing out and in | Not checked |
| Typo in the settings file shows in the menu | Not checked |
| Windows animations off: break still fades in and out | Passed 2026-12-23, hidden desktop |
| Starting a second copy shows a message | Not checked |
| Settings window: all seven pages, shortcuts, own picture and sound, Cancel, deleting the history | Passed 2026-12-23, hidden desktop |
| Settings window after the redesign: pages at 100%, 125%, 150% and 200% scaling, keyboard focus, disabled and switched-on rows | Passed 2026-12-23, hidden desktop, pictures |
| Settings window: high contrast theme | Not checked |
| Terminal commands, also with `>` and a pipe in cmd | Passed 2026-12-23, hidden desktop |
| Own scripts at break start and end | Passed 2026-12-23, hidden desktop |
| Small blink reminder appears, lets clicks through and goes away | Passed 2026-12-23, hidden desktop |
| Eye exercises and own picture on the break | Passed 2026-12-23, hidden desktop |
| Microphone in use is noticed and names the app | Passed 2026-12-23, test program |
| Break waits for a real call, and comes after it | Not checked |
| Shortcuts with real key presses | Not checked |
| Break waits while Do Not Disturb is really on | Not checked |
| Own sound can be heard | Not checked |
| Installer: both pages, Start menu and Installed apps entries, uninstall | Passed 2026-12-23, hidden desktop |
| One-click update, from the menu and from Check for updates | Passed 2026-12-23, hidden desktop, local server |
| Failed update (damaged, missing, file in use) keeps the old version | Passed 2026-12-23, hidden desktop, local server |
| Clicking the update notification | Not checked |
| Update from GitHub itself | Not checked |
| Copy from the zip opens the download page | Not checked |
