use crate::{
    control::{Control, HELP},
    platform::BreakArgs,
    update::Version,
};
use eyeprotect_core::{
    engine::{BreakKind, Nudge, Outcome},
    settings::BreakStyle,
};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Mode {
    Background,
    BreakScreen(BreakArgs),
    Settings,
    /// Entries as written by `menu::to_lines`.
    Menu(Vec<String>),
    /// The background app, started again by an update.
    Updated,
    /// Looks for a newer version. Shows the result only if `show` is set.
    CheckForUpdate {
        show: bool,
    },
    InstallUpdate(Version),
    /// Answers which program is using the microphone.
    FindCall,
    /// Answers whether a video is playing.
    FindVideo,
    /// Choices made in the installer.
    Setup {
        login: bool,
        updates: bool,
    },
    Version,
    Help,
    /// A command from a terminal, for the copy that is running.
    Control(Control),
    PlaySound(String),
}

pub fn parse_args(args: impl Iterator<Item = String>) -> Result<Mode, String> {
    let (mut break_screen, mut strict, mut snooze, mut note) = (false, false, true, None);
    let (mut length, mut kind, mut style) = (None, None, None);
    let (mut title, mut text, mut picture) = (String::new(), String::new(), String::new());
    let mut guide = false;
    let mut args = args.peekable();
    if args.peek().is_none() {
        return Ok(Mode::Background);
    }
    let mut first = true;
    while let Some(arg) = args.next() {
        let first = std::mem::take(&mut first);
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" | "help" => return Ok(Mode::Help),
            "--play-sound" => return Ok(Mode::PlaySound(value()?)),
            word if first && !word.starts_with('-') => {
                let minutes = args.next();
                let control = Control::parse(word, minutes.as_deref());
                let known = control.filter(|_| args.next().is_none());
                return known.map(Mode::Control).ok_or(format!("Not understood. Try:\n{HELP}"));
            }
            "--version" => return Ok(Mode::Version),
            "--menu" => return Ok(Mode::Menu(args.collect())),
            "--settings" => return Ok(Mode::Settings),
            "--find-call" => return Ok(Mode::FindCall),
            "--find-video" => return Ok(Mode::FindVideo),
            "--updated" => return Ok(Mode::Updated),
            "--check-update" => return Ok(Mode::CheckForUpdate { show: false }),
            "--check-update-now" => return Ok(Mode::CheckForUpdate { show: true }),
            "--install-update" => {
                let version = Version::parse(&value()?).ok_or("not a version number")?;
                return Ok(Mode::InstallUpdate(version));
            }
            "--setup" => {
                let mut choice = |name: &str| match value()?.strip_prefix(name) {
                    Some("=on") => Ok(true),
                    Some("=off") => Ok(false),
                    _ => Err(format!("--setup needs {name}=on or {name}=off")),
                };
                let (login, updates) = (choice("login")?, choice("updates")?);
                return Ok(Mode::Setup { login, updates });
            }
            "--break-screen" => break_screen = true,
            "--title" => title = value()?,
            "--text" => text = value()?,
            "--strict" => strict = true,
            "--no-snooze" => snooze = false,
            "--note" => {
                note = Some(match value()?.as_str() {
                    "blink" => Nudge::Blink,
                    "posture" => Nudge::Posture,
                    _ => return Err("--note must be blink or posture".into()),
                })
            }
            "--guide" => guide = true,
            "--picture" => picture = value()?,
            "--seconds" => {
                let seconds = value()?.parse().ok().filter(|s| *s > 0);
                length = Some(seconds.ok_or("--seconds must be a positive whole number")?);
            }
            "--kind" => {
                kind = Some(match value()?.as_str() {
                    "short" => BreakKind::Short,
                    "long" => BreakKind::Long,
                    _ => return Err("--kind must be short or long".into()),
                })
            }
            "--style" => {
                style = Some(match value()?.as_str() {
                    "fullscreen" => BreakStyle::Fullscreen,
                    "popup" => BreakStyle::Popup,
                    _ => return Err("--style must be fullscreen or popup".into()),
                })
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    match (break_screen, length, kind, style) {
        (true, Some(seconds), Some(kind), Some(style)) => {
            let length = Duration::from_secs(seconds);
            Ok(Mode::BreakScreen(BreakArgs {
                length,
                kind,
                guide,
                picture,
                strict,
                snooze,
                note,
                style,
                title,
                text,
            }))
        }
        _ => Err("--break-screen needs --seconds, --kind and --style".into()),
    }
}

pub fn to_args(b: &BreakArgs) -> Vec<String> {
    let seconds = b.length.as_secs().to_string();
    let kind = match b.kind {
        BreakKind::Short => "short",
        BreakKind::Long => "long",
    };
    let style = match b.style {
        BreakStyle::Fullscreen => "fullscreen",
        BreakStyle::Popup => "popup",
    };
    let mut args = vec!["--break-screen", "--seconds", &seconds, "--kind", kind, "--style", style];
    args.extend(["--title", &b.title, "--text", &b.text]);
    if !b.picture.is_empty() {
        args.extend(["--picture", &b.picture]);
    }
    if let Some(note) = b.note {
        let word = match note {
            Nudge::Blink => "blink",
            Nudge::Posture => "posture",
        };
        args.extend(["--note", word]);
    }
    let flags = [(b.strict, "--strict"), (!b.snooze, "--no-snooze"), (b.guide, "--guide")];
    for (on, arg) in flags {
        if on {
            args.push(arg);
        }
    }
    args.into_iter().map(String::from).collect()
}

pub fn exit_code(o: Outcome) -> u8 {
    match o {
        Outcome::Completed => 0,
        Outcome::Skipped => 10,
        Outcome::Snoozed => 11,
    }
}

/// Clear of 0, 1 and 101, which mean nothing chosen, a failure and a crash.
const MENU_CODES: u8 = 20;

/// The exit code for the menu entry with this number, counting from 1.
pub fn menu_code(number: Option<usize>) -> u8 {
    number.and_then(|n| u8::try_from(n).ok()).map_or(0, |n| MENU_CODES.saturating_add(n))
}

pub fn menu_number(code: u32) -> Option<usize> {
    let number = (code as usize).checked_sub(MENU_CODES.into())?;
    (1..=80).contains(&number).then_some(number)
}

pub fn outcome_from_code(code: u32) -> Option<Outcome> {
    [Outcome::Completed, Outcome::Skipped, Outcome::Snoozed]
        .into_iter()
        .find(|o| u32::from(exit_code(*o)) == code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eyeprotect_core::{
        engine::{BreakKind, Nudge},
        settings::BreakStyle,
    };
    use std::time::Duration;

    fn parse(line: &str) -> Result<Mode, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn args_round_trip() {
        for (kind, style, strict, note) in [
            (BreakKind::Short, BreakStyle::Fullscreen, false, None),
            (BreakKind::Long, BreakStyle::Popup, true, Some(Nudge::Blink)),
            (BreakKind::Short, BreakStyle::Popup, true, Some(Nudge::Posture)),
        ] {
            let length = Duration::from_secs(20);
            let (title, text) = ("Say \"hi\" --strict".into(), String::new());
            let snooze = strict;
            let (guide, picture) = (strict, if strict { "a b.jpg" } else { "" }.to_string());
            let b = BreakArgs {
                length,
                kind,
                strict,
                snooze,
                note,
                guide,
                picture,
                style,
                title,
                text,
            };
            assert_eq!(parse_args(to_args(&b).into_iter()), Ok(Mode::BreakScreen(b)));
        }
    }

    #[test]
    fn menu_answers_round_trip() {
        for n in 1..=80 {
            assert_eq!(menu_number(menu_code(Some(n)).into()), Some(n));
        }
        for code in [menu_code(None).into(), 1, 20, 101, 0xC000_0005] {
            assert_eq!(menu_number(code), None, "{code}");
        }
        let lines = vec!["label:--strict".to_string(), "button:Quit".to_string()];
        let args = ["--menu".to_string()].into_iter().chain(lines.clone());
        assert_eq!(parse_args(args), Ok(Mode::Menu(lines)));
    }

    #[test]
    fn plain_modes() {
        assert_eq!(parse("--settings"), Ok(Mode::Settings));
        assert_eq!(parse(""), Ok(Mode::Background));
        assert_eq!(parse("--version"), Ok(Mode::Version));
        assert_eq!(parse("help"), Ok(Mode::Help));
        assert_eq!(parse("pause 30"), Ok(Mode::Control(Control::Pause(Some(30)))));
        assert_eq!(parse("status"), Ok(Mode::Control(Control::Status)));
        assert_eq!(parse("--play-sound a.wav"), Ok(Mode::PlaySound("a.wav".into())));
        assert_eq!(parse("--find-call"), Ok(Mode::FindCall));
        assert_eq!(parse("--find-video"), Ok(Mode::FindVideo));
        assert_eq!(parse("--updated"), Ok(Mode::Updated));
        assert_eq!(parse("--check-update"), Ok(Mode::CheckForUpdate { show: false }));
        assert_eq!(parse("--check-update-now"), Ok(Mode::CheckForUpdate { show: true }));
        let version = Version::parse("1.2.3").unwrap();
        assert_eq!(parse("--install-update 1.2.3"), Ok(Mode::InstallUpdate(version)));
        let setup = Mode::Setup { login: true, updates: false };
        assert_eq!(parse("--setup login=on updates=off"), Ok(setup));
    }

    #[test]
    fn bad_arguments_are_errors() {
        for line in [
            "--nope",
            "nope",
            "pause 30 40",
            "--strict pause",
            "--play-sound",
            "--install-update",
            "--install-update ../evil",
            "--setup",
            "--setup login=on",
            "--setup updates=on login=on",
            "--setup login=yes updates=on",
            "--break-screen",
            "--break-screen --seconds 0 --kind short --style popup",
            "--break-screen --seconds x --kind short --style popup",
            "--break-screen --seconds 5 --kind tiny --style popup",
            "--break-screen --seconds 5 --kind short --style",
            "--break-screen --seconds 5 --kind short --style popup --note",
            "--break-screen --seconds 5 --kind short --style popup --note sit",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn codes_round_trip() {
        for (o, code) in [(Outcome::Completed, 0), (Outcome::Skipped, 10), (Outcome::Snoozed, 11)] {
            assert_eq!(exit_code(o), code);
            assert_eq!(outcome_from_code(code.into()), Some(o));
        }
        assert_eq!(outcome_from_code(101), None);
    }
}
