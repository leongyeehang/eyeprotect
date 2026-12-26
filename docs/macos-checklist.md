# macOS checks by hand

Set `break_every_minutes = 1` and `break_length_seconds = 5` in the settings file first. "Scripted" means started and watched by a script on a real desktop, not used by a person. All on a Mac mini with macOS 27.3 and one 4K monitor.

| Check | Result |
|---|---|
| Break covers the whole screen, with the menu bar and the Dock | Passed 2026-12-25, scripted |
| The app that was in front returns after a break | Passed 2026-12-25, scripted. |
| Popup and small notes appear bottom-right without taking focus | Passed 2026-12-25, scripted |
| Small note shows over a fullscreen app | Passed 2026-12-25, scripted |
| Countdown beside the menu bar icon | Passed 2026-12-25, scripted |
| Fullscreen window is noticed, a maximised one is not | Passed 2026-12-25, scripted |
| Edited settings are picked up without opening the menu | Passed 2026-12-25, scripted |
| Typo in the settings file shows in the menu | Passed 2026-12-25, scripted |
| Break screen that hangs is closed | Passed 2026-12-25, scripted |
| Updating with the steps in the README, also after macOS has blocked the program | Passed 2026-12-26, scripted |
| Exclamation mark and menu line after two break screens in a row fail | Not checked on screen, only in unit tests |
| Own scripts at break start and end | Passed 2026-12-25, scripted |
| Starting a second copy shows a message | Passed 2026-12-25, scripted |
| Settings window: all pages, every switch, slider, number and text, a number out of range, closing | Passed 2026-12-25, scripted, pictures |
| Change in the settings window reaches the app at once | Passed 2026-12-25, scripted |
| Settings window with the mouse and keyboard, copy and paste, light mode, VoiceOver | Not checked |
| Choosing Settings again brings the open window to the front | Not checked |
| Deleting the history | Not checked |
| Start at login: the file is made and removed | Passed 2026-12-25, scripted |
| Start at login, after logging out and in | Not checked |
| Skip with Esc and Snooze with S | Not checked |
| Skip and Snooze with the mouse, also on the popup | Not checked |
| Strict break: holding Esc, and holding the button, exits | Not checked |
| Every menu entry | Not checked |
| Full screen break waits for a fullscreen app, and comes after it | Not checked |
| Full screen break over a fullscreen app, with waiting turned off | Not checked |
| Away after 5 minutes without input | Not checked |
| Sleep and wake | Not checked |
| Sound at the end of a break can be heard | Not checked |
| Break while the screen is locked: nothing is shown, and the next one comes as usual | Not checked |
| Two monitors, including different scaling | Not checked |
| MacBook with a camera notch | Not checked |
