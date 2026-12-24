use crate::{hours::WorkingHours, shortcut::Shortcut};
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

# Wait while an app is using the microphone, as in a call: true or false.
hold_during_calls = false

# Count watching a video as being there, even without touching anything: true or false.
notice_videos = false

# Wait while Do Not Disturb is on in Windows: true or false.
hold_during_do_not_disturb = false

# Hide Snooze and Skip: true or false. Holding Esc for 5 seconds still exits.
strict = false

# How often you can snooze the same break: 0 to 10. 0 means as often as you like.
snooze_limit = 0

# Play a sound when a break ends: true or false.
sound = false

# Your own sound (.wav or .mp3) instead of the Windows one. An empty text ("") means none.
sound_file = ""

# Your own picture behind a full screen break, instead of the blur. "" means none.
background_picture = ""

# Count breaks taken, skipped and snoozed in a file next to this one: true or false.
keep_history = false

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
# Guide me through eye exercises: true or false.
exercises = false

# Only remind during these hours.
[working_hours]
# true or false.
enabled = false
# Any of: mon, tue, wed, thu, fri, sat, sun.
days = ["mon", "tue", "wed", "thu", "fri"]
# 24-hour times. An end before the start runs past midnight; equal times mean all day.
start = "09:00"
end = "17:30"

# A small note between breaks that disappears by itself.
[blink_reminders]
# true or false.
enabled = true
# Minutes between them: 1 to 120.
every_minutes = 3

[posture_reminders]
# true or false.
enabled = true
# Minutes between them: 1 to 120.
every_minutes = 30

# Keys that work in any app, such as "Ctrl+Alt+P". An empty text ("") means none.
[shortcuts]
# Pause until pressed again.
pause = ""
take_break = ""

# Programs or scripts to run. An empty text ("") means none.
[scripts]
break_starts = ""
break_ends = ""

# Your own words, up to 120 characters each. An empty text ("") is left out.
[messages]
short_title = "Look at something 20 feet (6 m) away"
short_text = "Blink slowly"
short_reminder = "Eye break in 10 seconds"
long_title = "Stand up and rest your eyes"
long_text = "Blink slowly"
long_reminder = "Long break in 10 seconds"
blink = "Blink a few times"
posture = "Sit up and relax your shoulders"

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
    pub exercises: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scripts {
    pub break_starts: String,
    pub break_ends: String,
}

/// The longest path or command allowed, in characters.
pub const PATH_LIMIT: usize = 1000;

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
    pub blink: String,
    pub posture: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    ShortTitle,
    ShortText,
    ShortReminder,
    LongTitle,
    LongText,
    LongReminder,
    Blink,
    Posture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reminders {
    pub enabled: bool,
    pub every: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shortcuts {
    pub pause: Option<Shortcut>,
    pub take_break: Option<Shortcut>,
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
    pub hold_during_calls: bool,
    pub notice_videos: bool,
    pub hold_during_do_not_disturb: bool,
    pub strict: bool,
    pub sound: bool,
    pub sound_file: String,
    pub background_picture: String,
    pub keep_history: bool,
    pub scripts: Scripts,
    pub snooze_limit: u32,
    pub blink_reminders: Reminders,
    pub posture_reminders: Reminders,
    pub shortcuts: Shortcuts,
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
    HoldDuringCalls(bool),
    NoticeVideos(bool),
    HoldDuringDoNotDisturb(bool),
    LongBreaks(bool),
    BreakStyle(BreakStyle),
    Strict(bool),
    Sound(bool),
    SoundFile(String),
    BackgroundPicture(String),
    KeepHistory(bool),
    Exercises(bool),
    StartScript(String),
    EndScript(String),
    SnoozeLimit(u32),
    BlinkReminders(bool),
    BlinkEvery(Duration),
    PostureReminders(bool),
    PostureEvery(Duration),
    PauseShortcut(Option<Shortcut>),
    TakeBreakShortcut(Option<Shortcut>),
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
            hold_during_calls: false,
            notice_videos: false,
            hold_during_do_not_disturb: false,
            strict: false,
            sound: false,
            sound_file: String::new(),
            background_picture: String::new(),
            keep_history: false,
            scripts: Scripts::default(),
            snooze_limit: 0,
            blink_reminders: Reminders { enabled: true, every: Duration::from_secs(3 * 60) },
            posture_reminders: Reminders { enabled: true, every: Duration::from_secs(30 * 60) },
            shortcuts: Shortcuts::default(),
            check_for_updates: true,
            long_breaks: LongBreaks {
                enabled: false,
                after: Duration::from_secs(60 * 60),
                length: Duration::from_secs(5 * 60),
                exercises: false,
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
                blink: "Blink a few times".into(),
                posture: "Sit up and relax your shoulders".into(),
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
                "hold_during_calls" => s.hold_during_calls = boolean(key, item)?,
                "notice_videos" => s.notice_videos = boolean(key, item)?,
                "hold_during_do_not_disturb" => s.hold_during_do_not_disturb = boolean(key, item)?,
                "strict" => s.strict = boolean(key, item)?,
                "sound" => s.sound = boolean(key, item)?,
                "sound_file" => s.sound_file = path(key, item)?,
                "background_picture" => s.background_picture = path(key, item)?,
                "keep_history" => s.keep_history = boolean(key, item)?,
                "scripts" => read_scripts(section(key, item)?, &mut s.scripts)?,
                "snooze_limit" => s.snooze_limit = whole(key, item, 0..=10)? as u32,
                "blink_reminders" => read_reminders(section(key, item)?, &mut s.blink_reminders)?,
                "posture_reminders" => {
                    read_reminders(section(key, item)?, &mut s.posture_reminders)?
                }
                "shortcuts" => read_shortcuts(section(key, item)?, &mut s.shortcuts)?,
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
            "exercises" => out.exercises = boolean(key, item)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn read_reminders(table: &dyn TableLike, out: &mut Reminders) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        match key {
            "enabled" => out.enabled = boolean(key, item)?,
            "every_minutes" => out.every = minutes(key, item, 1..=120)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn read_shortcuts(table: &dyn TableLike, out: &mut Shortcuts) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        let target = match key {
            "pause" => &mut out.pause,
            "take_break" => &mut out.take_break,
            _ => return Err(unknown(key)),
        };
        let error = || expected(key, "keys such as \"Ctrl+Alt+P\", or \"\" for none");
        *target = match item.as_str().ok_or_else(error)? {
            "" => None,
            text => Some(Shortcut::parse(text).ok_or_else(error)?),
        };
    }
    if out.pause.is_some() && out.pause == out.take_break {
        return Err(expected("take_break", "different from pause"));
    }
    Ok(())
}

fn read_scripts(table: &dyn TableLike, out: &mut Scripts) -> Result<(), SettingsError> {
    for (key, item) in table.iter() {
        match key {
            "break_starts" => out.break_starts = path(key, item)?,
            "break_ends" => out.break_ends = path(key, item)?,
            _ => return Err(unknown(key)),
        }
    }
    Ok(())
}

fn path(key: &str, item: &Item) -> Result<String, SettingsError> {
    let usable = |t: &&str| t.chars().count() <= PATH_LIMIT && !t.contains(char::is_control);
    let text = item.as_str().filter(usable);
    // In double quotes, TOML reads some letters after a \\ as something else.
    let what = "one line of text. Put paths in single quotes, such as 'C:\\new\\bell.wav'";
    Ok(text.ok_or_else(|| expected(key, what))?.trim().into())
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
            "blink" => &mut out.blink,
            "posture" => &mut out.posture,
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
    whole(key, item, range).map(Duration::from_secs)
}

fn whole(key: &str, item: &Item, range: RangeInclusive<u64>) -> Result<u64, SettingsError> {
    item.as_integer().and_then(|n| u64::try_from(n).ok()).filter(|n| range.contains(n)).ok_or_else(
        || expected(key, &format!("a whole number from {} to {}", range.start(), range.end())),
    )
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
        Change::HoldDuringCalls(on) => set(root, "hold_during_calls", (*on).into()),
        Change::NoticeVideos(on) => set(root, "notice_videos", (*on).into()),
        Change::HoldDuringDoNotDisturb(on) => set(root, "hold_during_do_not_disturb", (*on).into()),
        Change::BreakStyle(BreakStyle::Fullscreen) => set(root, "break_style", "fullscreen".into()),
        Change::BreakStyle(BreakStyle::Popup) => set(root, "break_style", "popup".into()),
        Change::Strict(on) => set(root, "strict", (*on).into()),
        Change::Sound(on) => set(root, "sound", (*on).into()),
        Change::SoundFile(file) => set(root, "sound_file", file.as_str().into()),
        Change::BackgroundPicture(file) => set(root, "background_picture", file.as_str().into()),
        Change::KeepHistory(on) => set(root, "keep_history", (*on).into()),
        Change::Exercises(on) => set_in(root, "long_breaks", "exercises", (*on).into()),
        Change::StartScript(line) => set_in(root, "scripts", "break_starts", line.as_str().into()),
        Change::EndScript(line) => set_in(root, "scripts", "break_ends", line.as_str().into()),
        Change::SnoozeLimit(n) => set(root, "snooze_limit", whole((*n).into())),
        Change::BlinkReminders(on) => set_in(root, "blink_reminders", "enabled", (*on).into()),
        Change::BlinkEvery(d) => {
            set_in(root, "blink_reminders", "every_minutes", whole(d.as_secs() / 60))
        }
        Change::PostureReminders(on) => set_in(root, "posture_reminders", "enabled", (*on).into()),
        Change::PostureEvery(d) => {
            set_in(root, "posture_reminders", "every_minutes", whole(d.as_secs() / 60))
        }
        Change::PauseShortcut(keys) => set_in(root, "shortcuts", "pause", keys_text(keys)),
        Change::TakeBreakShortcut(keys) => set_in(root, "shortcuts", "take_break", keys_text(keys)),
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
                Message::Blink => "blink",
                Message::Posture => "posture",
            };
            set_in(root, "messages", key, text.as_str().into());
        }
    }
    let text = doc.to_string();
    Settings::parse(&text)?; // never write something that could not be read back
    Ok(text)
}

fn keys_text(keys: &Option<Shortcut>) -> Value {
    keys.map(|k| k.to_string()).unwrap_or_default().into()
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
    fn small_reminders_start_on_and_no_app_is_chosen() {
        let s = Settings::default();
        assert_eq!(s.blink_reminders, Reminders { enabled: true, every: mins(3) });
        assert_eq!(s.posture_reminders, Reminders { enabled: true, every: mins(30) });
        assert_eq!(s.pause_for_apps, PauseForApps { enabled: false, apps: vec![] });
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
        assert_eq!(
            s.long_breaks,
            LongBreaks { enabled: true, after: mins(90), length: mins(10), exercises: false }
        );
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
    fn timing_checks_can_be_switched() {
        let s = Settings::parse("").unwrap();
        let shown = (s.hold_during_calls, s.notice_videos, s.hold_during_do_not_disturb);
        assert_eq!(shown, (false, false, false));
        for text in ["", DEFAULT_FILE] {
            let set = |c| Settings::parse(&apply_change(text, &c).unwrap()).unwrap();
            assert!(set(Change::HoldDuringCalls(true)).hold_during_calls);
            assert!(set(Change::NoticeVideos(true)).notice_videos);
            assert!(set(Change::HoldDuringDoNotDisturb(true)).hold_during_do_not_disturb);
        }
    }

    #[test]
    fn control_settings_read_back() {
        let keys = Shortcut::parse("Ctrl+Alt+P");
        for text in ["", DEFAULT_FILE] {
            let set = |c| Settings::parse(&apply_change(text, &c).unwrap()).unwrap();
            assert_eq!(set(Change::SnoozeLimit(3)).snooze_limit, 3);
            assert!(set(Change::BlinkReminders(true)).blink_reminders.enabled);
            assert_eq!(set(Change::BlinkEvery(mins(9))).blink_reminders.every, mins(9));
            assert!(set(Change::PostureReminders(true)).posture_reminders.enabled);
            assert_eq!(set(Change::PostureEvery(mins(9))).posture_reminders.every, mins(9));
            assert_eq!(set(Change::PauseShortcut(keys)).shortcuts.pause, keys);
            assert_eq!(set(Change::TakeBreakShortcut(keys)).shortcuts.take_break, keys);
            assert_eq!(set(Change::PauseShortcut(None)).shortcuts.pause, None);
            assert_eq!(set(Change::Message(Message::Blink, "b".into())).messages.blink, "b");
            assert_eq!(set(Change::Message(Message::Posture, "p".into())).messages.posture, "p");
        }
    }

    #[test]
    fn files_and_scripts_read_back() {
        let file = r"C:\\new folder\\ü 'x' & y.wav";
        for text in ["", DEFAULT_FILE] {
            let set = |c| Settings::parse(&apply_change(text, &c).unwrap()).unwrap();
            assert_eq!(set(Change::SoundFile(file.into())).sound_file, file);
            assert_eq!(set(Change::BackgroundPicture(file.into())).background_picture, file);
            assert!(set(Change::KeepHistory(true)).keep_history);
            assert!(set(Change::Exercises(true)).long_breaks.exercises);
            assert_eq!(set(Change::StartScript(file.into())).scripts.break_starts, file);
            assert_eq!(set(Change::EndScript(file.into())).scripts.break_ends, file);
        }
        assert!(error("sound_file = 'a\tb'").contains("single quotes"));
        assert!(error("[scripts]\nbreak_starts = 5").contains("break_starts"));
    }

    #[test]
    fn control_settings_are_checked() {
        for (text, key) in [
            ("snooze_limit = 11", "snooze_limit"),
            ("[blink_reminders]\nevery_minutes = 0", "every_minutes"),
            ("[posture_reminders]\nevery_minutes = 121", "every_minutes"),
            ("[shortcuts]\npause = 'P'", "pause"),
            ("[shortcuts]\npause = 'Ctrl+Alt+P'\ntake_break = 'alt+ctrl+p'", "take_break"),
        ] {
            assert!(error(text).contains(key), "{text} gave {}", error(text));
        }
    }

    #[test]
    fn change_refuses_broken_file() {
        for text in ["not toml [", "strict = 1"] {
            assert!(apply_change(text, &Change::LongBreaks(true)).is_err());
        }
    }
}
