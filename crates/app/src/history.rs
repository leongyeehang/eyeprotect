//! Breaks taken, skipped and snoozed, one line each: time, kind and what happened.
use eyeprotect_core::engine::{BreakKind, Outcome};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Many years of breaks. After that, the older half goes.
const LIMIT: u64 = 1024 * 1024;
const WEEK: u64 = 7 * 24 * 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub taken: u32,
    pub skipped: u32,
    pub snoozed: u32,
}

/// The history belongs next to the settings.
pub fn path(settings: &Path) -> PathBuf {
    settings.with_file_name("history.csv")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub fn kind_word(kind: BreakKind) -> &'static str {
    match kind {
        BreakKind::Short => "short",
        BreakKind::Long => "long",
    }
}

pub fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Completed => "taken",
        Outcome::Skipped => "skipped",
        Outcome::Snoozed => "snoozed",
    }
}

pub fn line(kind: BreakKind, outcome: Outcome) -> String {
    format!("{},{},{}\n", now(), kind_word(kind), outcome_word(outcome))
}

pub fn add(file: &Path, lines: &str) -> io::Result<()> {
    if fs::metadata(file).is_ok_and(|m| m.len() > LIMIT) {
        let text = fs::read_to_string(file)?;
        fs::write(file, newer_half(&text))?;
    }
    fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(lines.as_bytes())
}

fn newer_half(text: &str) -> &str {
    let middle = text.len() / 2;
    let end = text.as_bytes()[middle..].iter().position(|b| *b == b'\n');
    end.map_or("", |end| &text[middle + end + 1..])
}

pub fn last_week(file: &Path) -> Counts {
    count(&fs::read_to_string(file).unwrap_or_default(), now().saturating_sub(WEEK))
}

/// Lines that make no sense are left out.
fn count(text: &str, since: u64) -> Counts {
    let mut counts = Counts::default();
    for line in text.lines() {
        let mut parts = line.split(',');
        let recent = parts.next().and_then(|t| t.parse().ok()).is_some_and(|t: u64| t >= since);
        match parts.nth(1) {
            Some("taken") if recent => counts.taken += 1,
            Some("skipped") if recent => counts.skipped += 1,
            Some("snoozed") if recent => counts.snoozed += 1,
            _ => {}
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_store::tests::TempDir;

    #[test]
    fn breaks_are_counted() {
        let dir = TempDir::new();
        dir.write("");
        let file = path(&dir.file());
        assert_eq!(last_week(&file), Counts::default());
        for outcome in [Outcome::Completed, Outcome::Completed, Outcome::Skipped, Outcome::Snoozed]
        {
            add(&file, &line(BreakKind::Short, outcome)).unwrap();
        }
        assert_eq!(last_week(&file), Counts { taken: 2, skipped: 1, snoozed: 1 });
    }

    #[test]
    fn old_and_broken_lines_do_not_count() {
        let text = "99,short,taken\n100,long,taken\nx,short,taken\n\n200,short\n200,short,what\n";
        assert_eq!(count(text, 100), Counts { taken: 1, ..Counts::default() });
    }

    #[test]
    fn a_huge_file_keeps_whole_newer_lines() {
        assert_eq!(newer_half("1,a,b\n2,a,b\n3,a,b\n4,a,b\n"), "4,a,b\n");
        assert_eq!(newer_half("no line end"), "");
        let dir = TempDir::new();
        dir.write("");
        let file = path(&dir.file());
        let taken = line(BreakKind::Short, Outcome::Completed);
        fs::write(&file, taken.repeat(LIMIT as usize / taken.len() + 1)).unwrap();
        add(&file, &line(BreakKind::Long, Outcome::Skipped)).unwrap();
        assert!(fs::metadata(&file).unwrap().len() < LIMIT * 6 / 10);
        assert_eq!(last_week(&file).skipped, 1);
    }
}
