<img src="docs/logo.png" width="96" alt="eyeprotect logo: a green eye on a dark blue tile">

# eyeprotect

A tiny break reminder for your eyes. Every 20 minutes it asks you to look at something 20 feet (6 m) away for 20 seconds. The rest of the time it stays out of the way and uses almost nothing.

| While waiting for the next break | Private memory | Processor |
|---|---|---|
| **eyeprotect** | **1.4 MB** | none measurable |
| Sane Break 0.10.8 | 45.7 MB | 0.006% |
| Stretchly 1.22.1 | 183.2 MB | 0.017% |

Measured on one Windows 11 PC. See [how, and the limits](docs/footprint.md). A full screen break on a 4K monitor briefly uses about 34 MB more.

## Features

- **Your schedule:** a break every 1 to 240 minutes, for 5 seconds to 30 minutes. The usual choices are in the tray menu.
- **Two styles:** a smooth full screen blur, or a small popup in the corner that lets you keep working. Both show an eye that blinks slowly, so you can blink along.
- **Your words:** write what the break and the reminder say, in most languages.
- **Good timing:** warns you 10 seconds ahead, waits for fullscreen apps and presentations, and starts over when you have been away.
- **Pauses for the apps you choose:** the countdown stops while one of them is in front, for games or presenting. Off by default.
- **Snooze, skip or pause** whenever you need to.
- **Optional:** long breaks, working hours, a sound at the end, start at login, and a strict mode without snooze and skip. In strict mode, holding Esc or the exit button for 5 seconds always gets you out.
- **One-click updates:** when there is a new version, click the notification and it updates itself. You can turn the daily check off and look for updates only when you want to.
- **Private:** the only thing it goes online for is updates. A minute after starting, and then once a day, it asks GitHub for the newest version number, and it downloads an update only when you click. It sends nothing about you, though GitHub sees your internet address, as any website does. The blurred background is a copy of your screen that stays in memory and is never saved.

## Install

**Windows 10 or 11, 64-bit.** Linux and macOS are planned.

1. Download **`eyeprotect-setup.exe`** from the [latest release](https://github.com/leongyeehang/eyeprotect/releases/latest) and run it. It installs only for you, so it does not need an administrator.
2. Look for the green eye in the tray. Windows may hide it behind the **^** arrow.

**Without installing:** download `eyeprotect-windows-x64.zip` instead, unzip it to a folder where it can stay, and run `eyeprotect.exe`. This copy tells you about new versions and opens the download page, but does not replace itself.

The program is not signed, so Windows may show "Windows protected your PC". To continue, choose **More info**, then **Run anyway**. You can check the download against the `.sha256` file first:

```powershell
Get-FileHash .\eyeprotect-setup.exe
```

To uninstall, use **Installed apps** in Windows settings. For a copy from the zip, turn off **Start when I sign in** in the tray menu, choose **Quit** there, then delete the program folder and `%APPDATA%\eyeprotect`.

## Settings

Choose **Settings** in the tray menu. Changes are saved as you make them.

A few details, such as the days and times of working hours, are only in the settings file. **Open settings file** takes you there, and each setting is explained in the file. If something in it is wrong, the menu and the settings window show the problem, and the app keeps your last working settings.

## Known limits

- Reading, or watching a video in a window, for 5 minutes without touching the mouse or keyboard counts as being away.
- If you work in fullscreen apps, breaks wait until you leave them. Turn off **Wait while something is fullscreen** to get breaks anyway.
- A video behind the blur looks frozen until the break ends, because the background is a still picture.
- When a window running as administrator is in front, the break may not receive key presses. The mouse still works.
- If you disable eyeprotect under Startup apps in Task Manager, its settings may still show **Start when I sign in** as on.
- **Pause while I use certain apps** goes by program. Choosing a browser pauses for every website in it, and some games run under another program's name, so tick them in the list while they are open.
- Languages that join letters or run right to left, such as Arabic and Hindi, are not drawn correctly on the break screen.

## How it stays small

The background program is only a timer and a tray icon. The break screen, the settings window and even the tray menu are separate processes that exist only while you see them, so their memory is given back afterwards. There is no browser engine and no GPU use.

## Build from source

Install [Rust](https://rustup.rs) and the Visual Studio C++ build tools, then run the commands below. To build the installer as well, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `scripts\package-windows.ps1`.

```powershell
cargo test --workspace
cargo build --release
```

## Health note

This app follows the common 20-20-20 advice. Evidence for 20-second breaks is mixed, and this is not medical advice. If your eyes keep bothering you, see an eye care professional.

## Licence

[MIT](LICENSE). The embedded [Atkinson Hyperlegible Next](https://github.com/googlefonts/atkinson-hyperlegible-next) font is under the [SIL Open Font License](crates/app/assets/AtkinsonHyperlegibleNext-LICENSE.txt).
