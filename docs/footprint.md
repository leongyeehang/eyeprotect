# Footprint measurements

## Version 0.2.0, 2026-12-23

| While waiting | Private memory |
|---|---|
| Optional features off | 1.45 MB |
| Calls, videos, Do Not Disturb, a chosen app, both small reminders, a shortcut and a script on | 1.44 MB |

| While open, then given back | Private memory | Processor, share of one core |
|---|---|---|
| Full screen break, blurred | 34 MB | 7% |
| Full screen break, own picture | 42 MB | 8% |
| Full screen break, eye exercises | 34 MB | 9% |
| Popup break with exercises | 3.4 MB | 1% |

- **Method:** a test build of the same code on a separate, invisible Windows desktop, one 3840x2160 monitor, one short run each. Differences of 0.03 MB are normal between runs. Waiting memory was the same after 5,000 extra checks, which took about 0.02 ms each.
- **Limits:** a much shorter test than the one below, so it only shows that the new features add next to nothing while waiting. The break screens ran at the same time as each other.

## Finished app, 2026-12-23

| App | Private memory | Working set | CPU | Processes |
|---|---|---|---|---|
| eyeprotect 0.1.0 | 1.44 MB | 10.33 MB | 0% (none measurable) | 1 |
| Sane Break 0.10.8 | 45.65 MB | 59.27 MB | 0.0055% | 1 |
| Stretchly 1.22.1 | 183.23 MB | 317.92 MB | 0.0165% | 4 |

- **System:** Windows 11 Pro, build 26300, 20 logical processors. CPU is a share of all of them.
- **Method:** `scripts/measure-footprint.ps1`: 5 minutes to settle, then 10 minutes of samples, with no break showing. Default settings, except that Stretchly's short break interval was set to 60 minutes so that no break interrupted the run.
- **To repeat it with 0.3.0 or later:** turn off both small reminders first. They are on by default since then, and each one starts a short-lived second process, which stops the script.
- **Limits:** one PC, one run each. Sane Break and Stretchly were measured together, and the finished eyeprotect later the same day on its own. An earlier eyeprotect build measured alongside them used 1.49 MB.
- **After using the tray menu:** at most 1.59 MB while opening it 40 times, and 1.50 MB at the end.
- **Pausing for chosen apps:** no measurable difference in a short test with two apps chosen.
- **During a full screen break:** the break screen uses about 34 MB on one 3840x2160 monitor, all given back afterwards.

## Early test, 2026-12-23

A throwaway version with only a timer, tray icon and break screen, used to decide whether the approach was worth building. These are **not** the finished app's figures.

| App | Private memory | Working set | CPU | Processes |
|---|---|---|---|---|
| Throwaway test app | 1.5 MB | 11.19 MB | 0% | 1 |
| Sane Break 0.10.8 | 37.15 MB | 94.79 MB | 0.0052% | 1 |
| Stretchly 1.22.1 | 189.27 MB | 323.58 MB | 0.0169% | 4 |

- **System:** Windows 11 Pro, build 26300, 20 logical processors.
- **Method:** `scripts/measure-footprint.ps1 -SettleMinutes 0.3 -Minutes 1`, default settings, no break showing. The test app and Sane Break ran together; Stretchly was measured again shortly afterwards because a break had interrupted its first run.
- **During a break:** the test app's break screen added 34.1 MB. Memory returned to 1.5 MB afterwards.
- **Limit:** this run was short. Published figures use a 5-minute settle and a 10-minute measurement.
