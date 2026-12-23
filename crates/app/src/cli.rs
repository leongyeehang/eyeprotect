use crate::platform::BreakArgs;
use eyeprotect_core::{
    engine::{BreakKind, Outcome},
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
    Version,
}

pub fn parse_args(args: impl Iterator<Item = String>) -> Result<Mode, String> {
    let (mut break_screen, mut strict) = (false, false);
    let (mut length, mut kind, mut style) = (None, None, None);
    let (mut title, mut text) = (String::new(), String::new());
    let mut args = args.peekable();
    if args.peek().is_none() {
        return Ok(Mode::Background);
    }
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--version" => return Ok(Mode::Version),
            "--menu" => return Ok(Mode::Menu(args.collect())),
            "--settings" => return Ok(Mode::Settings),
            "--break-screen" => break_screen = true,
            "--title" => title = value()?,
            "--text" => text = value()?,
            "--strict" => strict = true,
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
            Ok(Mode::BreakScreen(BreakArgs { length, kind, strict, style, title, text }))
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
    if b.strict {
        args.push("--strict");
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
    use eyeprotect_core::{engine::BreakKind, settings::BreakStyle};
    use std::time::Duration;

    fn parse(line: &str) -> Result<Mode, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn args_round_trip() {
        for (kind, style, strict) in [
            (BreakKind::Short, BreakStyle::Fullscreen, false),
            (BreakKind::Long, BreakStyle::Popup, true),
        ] {
            let length = Duration::from_secs(20);
            let (title, text) = ("Say \"hi\" --strict".into(), String::new());
            let b = BreakArgs { length, kind, strict, style, title, text };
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
    }

    #[test]
    fn bad_arguments_are_errors() {
        for line in [
            "--nope",
            "--break-screen",
            "--break-screen --seconds 0 --kind short --style popup",
            "--break-screen --seconds x --kind short --style popup",
            "--break-screen --seconds 5 --kind tiny --style popup",
            "--break-screen --seconds 5 --kind short --style",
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
