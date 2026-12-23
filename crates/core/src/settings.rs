use crate::hours::WorkingHours;
use std::{ops::RangeInclusive, time::Duration};
use toml_edit::{value, Array, DocumentMut, Item, Table, TableLike, Value};

/// Written on first run. Must describe the same values as `Settings::default()`.
pub const DEFAULT_FILE: &str = r#"# Minutes between breaks: 1 to 240.
break_every_minutes = 20

# Length of a break in seconds: 5 to 1800.
break_length_seconds = 20

# "fullscreen" blurs every screen. "popup" shows a small card in the corner.
break_style = "fullscreen"

# Wait while a fullscreen app or presentation is active: true or false.
hold_during_fullscreen = true

# Hide Snooze and Skip: true or false. Holding Esc for 5 seconds still exits.
strict = false

# Play a sound when a break ends: true or false.
sound = false

# Ask GitHub after starting and then once a day whether there is a newer version: true or false.
check_for_updates = true

# A longer break that replaces the short one after enough work.
[long_breaks]
# true or false.
enabled = false
# Minutes of work before a long break: 10 to 480.
after_minutes = 60
# Length of a long break in minutes: 1 to 30.
length_minutes = 5

# Only remind during these hours.
[working_hours]
# true or false.
enabled = false
# Any of: mon, tue, wed, thu, fri, sat, sun.
days = ["mon", "tue", "wed", "thu", "fri"]
# 24-hour times. An end before the start runs past midnight; equal times mean all day.
start = "09:00"
end = "17:30"

# Your own words, up to 120 characters each. An empty text ("") is left out.
[messages]
short_title = "Look at something 20 feet (6 m) away"
short_text = "Blink slowly"
short_reminder = "Eye break in 10 seconds"
long_title = "Stand up and rest your eyes"
long_text = "Blink slowly"
long_reminder = "Long break in 10 seconds"

# Stop the countdown while you are using one of these apps.
[pause_for_apps]
# true or false.
enabled = false
# Program file names, such as "chrome.exe".
apps = []
"#;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BreakStyle {
    #[default]
    Fullscreen,
    Popup,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LongBreaks {
    pub enabled: bool,
    pub after: Duration,
    pub length: Duration,
}

/// The longest message allowed, in characters.
pub const MESSAGE_LIMIT: usize = 120;

/// The words shown to the user. Each is one line; an empty one is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Messages {
    pub short_title: String,
    pub short_text: String,
    pub short_reminder: String,
    pub long_title: String,
    pub long_text: String,
    pub long_reminder: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    ShortTitle,
    ShortText,
    ShortReminder,
    LongTitle,
    LongText,
    LongReminder,
}

/// Program file names, such as `chrome.exe`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PauseForApps {
    pub enabled: bool,
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub break_every: Duration,
    pub break_length: Duration,
    pub break_style: BreakStyle,
    pub hold_during_fullscreen: bool,
    pub strict: bool,
    pub sound: bool,
    pub check_for_updates: bool,
    pub long_breaks: LongBreaks,
    pub working_hours: WorkingHours,
    pub messages: Messages,
    pub pause_for_apps: PauseForApps,
}

/// One setting changed from the tray menu or the settings window.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    BreakEvery(Duration),
    BreakLength(Duration),
    HoldDuringFullscreen(bool),
    LongBreaks(bool),
    BreakStyle(BreakStyle),
    Strict(bool),
    Sound(bool),
    CheckForUpdates(bool),
    WorkingHours(bool),
    PauseForApps(bool),
    Apps(Vec<String>),
    Message(Message, String),
}

/// A message to show the user, naming the setting at fault.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsError(pub String);

impl Default for Settings {
    fn default() -> Self {
        Settings {
            break_every: Duration::from_secs(20 * 60),
            break_length: Duration::from_secs(20),
            break_style: BreakStyle::Fullscreen,
            hold_during_fullscreen: true,
            strict: false,
            sound: false,
            check_for_updates: true,
            long_breaks: LongBreaks {
                enabled: false,
                after: Duration::from_secs(60 * 60),
                length: Duration::from_secs(5 * 60),
            },
            working_hours: WorkingHours {
                enabled: false,
                days: [true, true, true, true, true, false, false],
                start: 9 * 60,
                end: 17 * 60 + 30,
            },
            messages: Messages {
                short_title: "Look at something 20 feet (6\u{a0}m) away".into(),
                short_text: "Blink slowly".into(),
                short_reminder: "Eye break in 10 seconds".into(),
                long_title: "Stand up and rest your eyes".into(),
                long_text: "Blink slowly".into(),
                long_reminder: "Long break in 10 seconds".into(),
            },
            pause_for_apps: PauseForApps::default(),
        }
    }
}

impl Settings {
    /// Missing keys keep their defaults. Unknown keys are errors, so typos get noticed.
    pub fn parse(text: &str) -> Result<Settings, SettingsError> {
        let doc = parse_document(text)?;
        let mut s = Settings::default();
        for (key, item) in doc.iter() {
            match key {
                "break_every_minutes" => s.break_every = minutes(key, item, 1..=240)?,
                "break_length_seconds" => s.break_length = seconds(key, item, 5..=1800)?,
                "break_style" => {
                    s.break_style = match item.as_str() {
                        Some("fullscreen") => BreakStyle::Fullscreen,
                        Some("popup") => BreakStyle::Popup,
                        _ => return Err(expected(key, "\"fullscreen\" or \"popup\"")),
                    }
                }
                "hold_during_fullscreen" => s.hold_during_fullscreen = boolean(key, item)?,
                "strict" => s.strict = boolean(key, item)?,
                "sound" => s.sound = boolean(key, item)?,
                "check_for_updates" => s.check_for_updates = boolean(key, item)?,
                "long_breaks" => read_long_breaks(section(key, item)?, &mut s.long_breaks)?,
                "working_hours" => read_hours(section(key, item)?, &mut s.working_hours)?,
                "messages" => read_messages(section(key, item)?, &mut s.messages)?,
                "pause_for_apps" => read_apps(section(key, item)?, &mut s.pause_for_apps)?,
                _ => return Err(unknown(key)),
            }
        }
        Ok(s)
    }
}

fn read_long_breaks(table: &dyn TableLike, out: &mut LongBreaks) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        match key {
            "enabled" => out.enabled = boolean(key, item)?,
            "after_minutes" => out.after = minutes(key, item, 10..=480)?,
            "length_minutes" => out.length = minutes(key, item, 1..=30)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn read_hours(table: &dyn TableLike, out: &mut WorkingHours) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        match key {
            "enabled" => out.enabled = boolean(key, item)?,
            "days" => out.days = days(key, item)?,
            "start" => out.start = time_of_day(key, item)?,
            "end" => out.end = time_of_day(key, item)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn read_messages(table: &dyn TableLike, out: &mut Messages) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        let target = match key {
            "short_title" => &mut out.short_title,
            "short_text" => &mut out.short_text,
            "short_reminder" => &mut out.short_reminder,
            "long_title" => &mut out.long_title,
            "long_text" => &mut out.long_text,
            "long_reminder" => &mut out.long_reminder,
            _ => return Err(unknown(key)),
        };
        let usable = |t: &&str| t.chars().count() <= MESSAGE_LIMIT && !t.contains(char::is_control);
        let text = item.as_str().filter(usable);
        *target = text.ok_or_else(|| expected(key, "one line of up to 120 characters"))?.into();
    }
    Ok(())
}

fn read_apps(table: &dyn TableLike, out: &mut PauseForApps) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        match key {
            "enabled" => out.enabled = boolean(key, item)?,
            "apps" => {
                let names = item.as_array().map(|a| a.iter().map(|v| v.as_str().map(String::from)));
                let error = || expected(key, "a list such as [\"chrome.exe\"]");
                out.apps = names.and_then(Iterator::collect).ok_or_else(error)?;
            }
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn parse_document(text: &str) -> Result<DocumentMut, SettingsError> {
    text.parse::<DocumentMut>().map_err(|e| {
        let start = e.span().map_or(0, |span| span.start);
        let line = text.bytes().take(start).filter(|b| *b == b'\n').count() + 1;
        let reason = e.message().lines().next().unwrap_or("invalid text");
        SettingsError(format!("line {line}: {reason}"))
    })
}

fn expected(key: &str, what: &str) -> SettingsError {
    SettingsError(format!("{key} must be {what}"))
}

fn unknown(key: &str) -> SettingsError {
    SettingsError(format!("unknown setting {key}"))
}

fn boolean(key: &str, item: &Item) -> Result<bool, SettingsError> {
    item.as_bool().ok_or_else(|| expected(key, "true or false"))
}

fn seconds(key: &str, item: &Item, range: RangeInclusive<u64>) -> Result<Duration, SettingsError> {
    item.as_integer()
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| range.contains(n))
        .map(Duration::from_secs)
        .ok_or_else(|| {
            expected(key, &format!("a whole number from {} to {}", range.start(), range.end()))
        })
}

fn minutes(key: &str, item: &Item, range: RangeInclusive<u64>) -> Result<Duration, SettingsError> {
    seconds(key, item, range).map(|d| d * 60)
}

fn section<'a>(key: &str, item: &'a Item) -> Result<&'a dyn TableLike, SettingsError> {
    item.as_table_like().ok_or_else(|| expected(key, "a section"))
}

fn days(key: &str, item: &Item) -> Result<[bool; 7], SettingsError> {
    const NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let error = || expected(key, "a list using mon, tue, wed, thu, fri, sat, sun");
    let mut out = [false; 7];
    for day in item.as_array().ok_or_else(error)? {
        let index = NAMES.iter().position(|n| day.as_str() == Some(n)).ok_or_else(error)?;
        out[index] = true;
    }
    Ok(out)
}

fn time_of_day(key: &str, item: &Item) -> Result<u16, SettingsError> {
    let parse = |text: &str| {
        let (hour, minute) = text.split_once(':')?;
        let (hour, minute) = (hour.parse::<u16>().ok()?, minute.parse::<u16>().ok()?);
        (hour < 24 && minute < 60).then_some(hour * 60 + minute)
    };
    item.as_str().and_then(parse).ok_or_else(|| expected(key, "a time such as \"09:00\""))
}

/// Edits one value in the file's text, keeping comments and layout.
pub fn apply_change(text: &str, change: &Change) -> Result<String, SettingsError> {
    Settings::parse(text)?;
    let mut doc = parse_document(text)?;
    let whole = |n: u64| Value::from(n as i64);
    let root = doc.as_table_mut();
    match change {
        Change::BreakEvery(d) => set(root, "break_every_minutes", whole(d.as_secs() / 60)),
        Change::BreakLength(d) => set(root, "break_length_seconds", whole(d.as_secs())),
        Change::HoldDuringFullscreen(on) => set(root, "hold_during_fullscreen", (*on).into()),
        Change::BreakStyle(BreakStyle::Fullscreen) => set(root, "break_style", "fullscreen".into()),
        Change::BreakStyle(BreakStyle::Popup) => set(root, "break_style", "popup".into()),
        Change::Strict(on) => set(root, "strict", (*on).into()),
        Change::Sound(on) => set(root, "sound", (*on).into()),
        Change::CheckForUpdates(on) => set(root, "check_for_updates", (*on).into()),
        Change::LongBreaks(on) => set_in(root, "long_breaks", "enabled", (*on).into()),
        Change::WorkingHours(on) => set_in(root, "working_hours", "enabled", (*on).into()),
        Change::PauseForApps(on) => set_in(root, "pause_for_apps", "enabled", (*on).into()),
        Change::Apps(apps) => {
            let list = apps.iter().map(String::as_str).collect::<Array>();
            set_in(root, "pause_for_apps", "apps", list.into());
        }
        Change::Message(which, text) => {
            let key = match which {
                Message::ShortTitle => "short_title",
                Message::ShortText => "short_text",
                Message::ShortReminder => "short_reminder",
                Message::LongTitle => "long_title",
                Message::LongText => "long_text",
                Message::LongReminder => "long_reminder",
            };
            set_in(root, "messages", key, text.as_str().into());
        }
    }
    let text = doc.to_string();
    Settings::parse(&text)?; // never write something that could not be read back
    Ok(text)
}

/// Like `set`, inside a section that is added if the file does not have it yet.
fn set_in(root: &mut Table, section: &str, key: &str, new: Value) {
    let section = root.entry(section).or_insert(Item::Table(Table::new()));
    if let Some(table) = section.as_table_like_mut() {
        set(table, key, new);
    }
}

/// Replaces a value but keeps the spacing and comment around it.
fn set(table: &mut dyn TableLike, key: &str, mut new: Value) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => {
            table.insert(key, value(new));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn mins(m: u64) -> Duration {
        Duration::from_secs(m * 60)
    }
    fn error(text: &str) -> String {
        Settings::parse(text).unwrap_err().0
    }

    #[test]
    fn default_file_matches_defaults() {
        assert_eq!(Settings::parse(DEFAULT_FILE), Ok(Settings::default()));
    }

    #[test]
    fn missing_keys_use_defaults() {
        assert_eq!(Settings::parse(""), Ok(Settings::default()));
    }

    #[test]
    fn ranges_are_enforced() {
        for (key, good, bad) in [
            ("break_every_minutes", [1, 240], [0, 241]),
            ("break_length_seconds", [5, 1800], [4, 1801]),
            ("long_breaks.after_minutes", [10, 480], [9, 481]),
            ("long_breaks.length_minutes", [1, 30], [0, 31]),
        ] {
            for v in good {
                assert!(Settings::parse(&format!("{key} = {v}")).is_ok(), "{key} = {v}");
            }
            for v in bad {
                let name = key.rsplit('.').next().unwrap();
                assert!(error(&format!("{key} = {v}")).contains(name), "{key} = {v}");
            }
        }
        assert!(error("break_every_minutes = -5").contains("break_every_minutes"));
    }

    #[test]
    fn byte_order_mark_is_accepted() {
        assert!(Settings::parse("\u{feff}sound = true").unwrap().sound);
    }

    #[test]
    fn values_are_read() {
        let s = Settings::parse(
            "break_every_minutes = 45\nbreak_length_seconds = 60\nbreak_style = 'popup'\n\
             hold_during_fullscreen = false\nstrict = true\nsound = true\n\
             [long_breaks]\nenabled = true\nafter_minutes = 90\nlength_minutes = 10\n\
             [working_hours]\nenabled = true\ndays = ['sat', 'sun']\nstart = '22:15'\nend = '06:00'",
        )
        .unwrap();
        assert_eq!(s.break_every, mins(45));
        assert_eq!(s.break_length, mins(1));
        assert_eq!(s.break_style, BreakStyle::Popup);
        assert!(!s.hold_during_fullscreen && s.strict && s.sound);
        assert_eq!(s.long_breaks, LongBreaks { enabled: true, after: mins(90), length: mins(10) });
        let days = [false, false, false, false, false, true, true];
        assert_eq!(s.working_hours, WorkingHours { enabled: true, days, start: 1335, end: 360 });
    }

    #[test]
    fn words_and_apps_are_read() {
        let s = Settings::parse(
            "[messages]\nshort_title = '看看远处'\nlong_text = ''\n\
             [pause_for_apps]\nenabled = true\napps = ['Zoom.exe', 'chrome.exe']",
        )
        .unwrap();
        assert_eq!(s.messages.short_title, "看看远处");
        assert_eq!(s.messages.long_text, "");
        assert_eq!(s.messages.short_text, "Blink slowly");
        assert!(s.pause_for_apps.enabled);
        assert_eq!(s.pause_for_apps.apps, ["Zoom.exe", "chrome.exe"]);
    }

    #[test]
    fn words_have_limits() {
        let title = |t: &str| Settings::parse(&format!("[messages]\nlong_title = \"{t}\""));
        assert!(title(&"看".repeat(120)).is_ok());
        for bad in ["x".repeat(121), "two\\nlines".into()] {
            assert!(title(&bad).unwrap_err().0.contains("long_title"));
        }
    }

    #[test]
    fn window_changes_read_back() {
        let nasty = "Say \"hi\" \\ # not a comment";
        let apps = vec!["a b.exe".to_string(), "c.exe".to_string()];
        for text in ["", "sound = false # old file\n", DEFAULT_FILE] {
            let set = |c| Settings::parse(&apply_change(text, &c).unwrap()).unwrap();
            assert!(set(Change::Strict(true)).strict);
            assert!(set(Change::Sound(true)).sound);
            assert!(set(Change::WorkingHours(true)).working_hours.enabled);
            assert!(set(Change::PauseForApps(true)).pause_for_apps.enabled);
            assert_eq!(set(Change::Apps(apps.clone())).pause_for_apps.apps, apps);
            for m in [Message::ShortTitle, Message::ShortText, Message::ShortReminder] {
                let words = set(Change::Message(m, nasty.into())).messages;
                let found = [words.short_title, words.short_text, words.short_reminder];
                assert_eq!(found.iter().filter(|w| *w == nasty).count(), 1, "{m:?}");
                assert_eq!(found[m as usize], nasty);
            }
            assert_eq!(
                set(Change::Message(Message::LongTitle, nasty.into())).messages.long_title,
                nasty
            );
            assert_eq!(
                set(Change::Message(Message::LongText, nasty.into())).messages.long_text,
                nasty
            );
            let words = set(Change::Message(Message::LongReminder, nasty.into())).messages;
            assert_eq!(words.long_reminder, nasty);
        }
    }

    #[test]
    fn unusable_words_are_not_saved() {
        let long = Change::Message(Message::ShortText, "x".repeat(121));
        assert!(apply_change(DEFAULT_FILE, &long).is_err());
    }

    #[test]
    fn errors_name_the_key() {
        for (text, key) in [
            ("break_every_minutes = \"x\"", "break_every_minutes"),
            ("break_evry_minutes = 20", "break_evry_minutes"),
            ("break_style = \"window\"", "break_style"),
            ("strict = 1", "strict"),
            ("long_breaks = 3", "long_breaks"),
            ("[long_breaks]\nenable = true", "enable"),
            ("[working_hours]\ndays = ['monday']", "days"),
            ("[working_hours]\nstart = '24:00'", "start"),
            ("[working_hours]\nend = '9.30'", "end"),
            ("[messages]\nshort_title = 5", "short_title"),
            ("[pause_for_apps]\napps = 'zoom.exe'", "apps"),
            ("[pause_for_apps]\napps = [1]", "apps"),
        ] {
            assert!(error(text).contains(key), "{text} gave {}", error(text));
        }
    }

    #[test]
    fn syntax_error_is_one_line_with_position() {
        let e = error("sound = true\nnot toml [");
        assert!(e.contains("line 2"), "{e}");
        assert!(!e.contains('\n'), "{e}");
    }

    #[test]
    fn change_keeps_comments() {
        let text = "# mine\nbreak_every_minutes = 20 # why\n";
        let out = apply_change(text, &Change::BreakEvery(mins(45))).unwrap();
        assert_eq!(out, "# mine\nbreak_every_minutes = 45 # why\n");
    }

    #[test]
    fn every_change_reads_back() {
        for text in ["", DEFAULT_FILE] {
            let set = |c| Settings::parse(&apply_change(text, &c).unwrap()).unwrap();
            assert_eq!(set(Change::BreakEvery(mins(30))).break_every, mins(30));
            let length = Duration::from_secs(30);
            assert_eq!(set(Change::BreakLength(length)).break_length, length);
            assert!(!set(Change::HoldDuringFullscreen(false)).hold_during_fullscreen);
            assert!(set(Change::LongBreaks(true)).long_breaks.enabled);
            assert_eq!(set(Change::BreakStyle(BreakStyle::Popup)).break_style, BreakStyle::Popup);
        }
    }

    #[test]
    fn update_checks_are_on_unless_turned_off() {
        assert!(Settings::parse("").unwrap().check_for_updates);
        assert!(DEFAULT_FILE.contains("\ncheck_for_updates = true\n"));
        for text in ["", "[messages]\nlong_text = ''\n", DEFAULT_FILE] {
            let out = apply_change(text, &Change::CheckForUpdates(false)).unwrap();
            assert!(!Settings::parse(&out).unwrap().check_for_updates, "{out}");
        }
        assert!(error("check_for_updates = 1").contains("check_for_updates"));
    }

    #[test]
    fn change_refuses_broken_file() {
        for text in ["not toml [", "strict = 1"] {
            assert!(apply_change(text, &Change::LongBreaks(true)).is_err());
        }
    }
}
