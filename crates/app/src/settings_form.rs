//! What the settings window shows and accepts, without any window code.
use eyeprotect_core::settings::{Message, Settings};
use std::ops::RangeInclusive;

pub const EVERY_MINUTES: RangeInclusive<u64> = 1..=240;
pub const LENGTH_SECONDS: RangeInclusive<u64> = 5..=1800;

/// In the order of `message_texts`.
pub const MESSAGES: [Message; 8] = [
    Message::ShortTitle,
    Message::ShortText,
    Message::ShortReminder,
    Message::LongTitle,
    Message::LongText,
    Message::LongReminder,
    Message::Blink,
    Message::Posture,
];

pub fn message_texts(s: &Settings) -> [&str; 8] {
    let m = &s.messages;
    [
        &m.short_title,
        &m.short_text,
        &m.short_reminder,
        &m.long_title,
        &m.long_text,
        &m.long_reminder,
        &m.blink,
        &m.posture,
    ]
    .map(String::as_str)
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppRow {
    /// Program file name, such as `chrome.exe`.
    pub file: String,
    pub title: String,
    pub ticked: bool,
    pub open: bool,
}

impl AppRow {
    pub fn text(&self) -> String {
        if self.open {
            self.title.clone()
        } else {
            format!("{} (not open now)", self.title)
        }
    }
}

/// Every open app plus every chosen one, by name. `open` holds file names and titles.
pub fn app_rows(
    chosen: &[String],
    open: &[(String, String)],
    title_of: impl Fn(&str) -> String,
) -> Vec<AppRow> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let row = |file: &str, title: String, open| AppRow {
        file: file.into(),
        title,
        ticked: chosen.iter().any(|c| same(c, file)),
        open,
    };
    let mut rows: Vec<AppRow> = open.iter().map(|(f, t)| row(f, t.clone(), true)).collect();
    for file in chosen {
        if !rows.iter().any(|r| same(&r.file, file)) {
            rows.push(row(file, title_of(file), false));
        }
    }
    rows.sort_by_key(|r| r.title.to_lowercase());
    rows
}

/// The chosen apps after ticking or clearing one of them.
pub fn with_app(chosen: &[String], file: &str, ticked: bool) -> Vec<String> {
    let mut apps = chosen.to_vec();
    apps.retain(|c| !c.eq_ignore_ascii_case(file));
    if ticked {
        apps.push(file.into());
    }
    apps
}

/// Programs that only start another one, so they are never in front themselves.
pub fn is_launcher(file: &str) -> bool {
    ["update.exe", "chrome_proxy.exe", "msedge_proxy.exe", "explorer.exe"]
        .iter()
        .any(|l| l.eq_ignore_ascii_case(file))
}

/// The scaling to draw at: `dpi`, or less if `needed` pixels would not fit in `available`.
pub fn fitted_dpi(dpi: u32, needed: i32, available: i32) -> u32 {
    if needed <= available || available <= 0 {
        return dpi;
    }
    (u64::from(dpi) * available as u64 / needed as u64) as u32
}

/// A whole number in range, or nothing.
pub fn number(text: &str, range: RangeInclusive<u64>) -> Option<u64> {
    text.trim().parse().ok().filter(|n| range.contains(n))
}

/// Pasted text may hold tabs, which a message cannot.
pub fn message(text: &str) -> String {
    text.trim().replace(char::is_control, " ")
}

/// The second line is an explanation.
pub fn long_breaks_label(s: &Settings) -> String {
    let minutes = |d: std::time::Duration| d.as_secs() / 60;
    let (length, after) = (minutes(s.long_breaks.length), minutes(s.long_breaks.after));
    let unit = if length == 1 { "minute" } else { "minutes" };
    format!("Take long breaks\n{length} {unit}, after every {after} minutes of work.")
}

pub fn working_hours_label(s: &Settings) -> String {
    let time = |t: u16| format!("{:02}:{:02}", t / 60, t % 60);
    let hours = &s.working_hours;
    let (start, end) = (time(hours.start), time(hours.end));
    format!("Only during working hours\n{start} to {end}. Change this in the settings file.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }
    fn open(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect()
    }

    #[test]
    fn open_and_chosen_apps_are_listed_once_by_name() {
        let open = open(&[("Zoom.exe", "Zoom Workplace"), ("chrome.exe", "Google Chrome")]);
        let rows = app_rows(&strings(&["ZOOM.EXE", "game.exe"]), &open, |f| f.replace(".exe", ""));
        let shown: Vec<_> = rows.iter().map(|r| (r.text(), r.ticked)).collect();
        let expected =
            [("game (not open now)", true), ("Google Chrome", false), ("Zoom Workplace", true)];
        assert_eq!(shown, expected.map(|(t, on)| (t.to_string(), on)));
    }

    #[test]
    fn ticking_adds_once_and_clearing_removes() {
        let chosen = strings(&["a.exe", "B.exe"]);
        assert_eq!(with_app(&chosen, "c.exe", true), ["a.exe", "B.exe", "c.exe"]);
        assert_eq!(with_app(&chosen, "b.EXE", false), ["a.exe"]);
        assert_eq!(with_app(&chosen, "A.exe", true).len(), 2);
    }

    #[test]
    fn launchers_are_known() {
        assert!(is_launcher("Update.exe") && !is_launcher("Discord.exe"));
    }

    #[test]
    fn window_shrinks_only_when_the_screen_is_too_small() {
        assert_eq!(fitted_dpi(144, 945, 1032), 144);
        let dpi = fitted_dpi(168, 1100, 1032);
        assert!(1100 * dpi / 168 <= 1032 && dpi > 150, "{dpi}");
        assert_eq!(fitted_dpi(96, 600, 0), 96);
    }

    #[test]
    fn numbers_must_be_whole_and_in_range() {
        for (text, value) in
            [("23", Some(23)), (" 1 ", Some(1)), ("240", Some(240)), ("241", None), ("0", None)]
        {
            assert_eq!(number(text, EVERY_MINUTES), value, "{text}");
        }
        for text in ["", "-5", "2.5", "99999999999999999999999"] {
            assert_eq!(number(text, LENGTH_SECONDS), None, "{text}");
        }
    }

    #[test]
    fn every_accepted_value_can_be_saved() {
        use eyeprotect_core::settings::{apply_change, Change, DEFAULT_FILE};
        use std::time::Duration;
        let saves = |c| apply_change(DEFAULT_FILE, &c).is_ok();
        for n in EVERY_MINUTES {
            assert!(saves(Change::BreakEvery(Duration::from_secs(n * 60))), "{n}");
        }
        for n in LENGTH_SECONDS {
            assert!(saves(Change::BreakLength(Duration::from_secs(n))), "{n}");
        }
        assert!(saves(Change::Message(Message::ShortText, message("a\tb\r\nc"))));
    }

    #[test]
    fn labels_show_the_values_in_use() {
        let mut s = Settings::default();
        assert_eq!(
            long_breaks_label(&s),
            "Take long breaks\n5 minutes, after every 60 minutes of work."
        );
        assert!(working_hours_label(&s).contains("\n09:00 to 17:30."));
        s.long_breaks.length = std::time::Duration::from_secs(60);
        assert!(long_breaks_label(&s).contains("1 minute, after"));
    }
}
