//! What is in the settings window: pages of cards with rows, in the order and words of the Windows
//! one. Only what works on macOS is listed.

/// Inside the window, in points.
pub const SIZE: (f64, f64) = (760.0, 612.0);
/// Width of the list of pages on the left.
pub const SIDE: f64 = 190.0;
/// Where the first card starts, and where the status line does.
pub const TOP: f64 = 58.0;
pub const STATUS_TOP: f64 = 570.0;
pub const HEADING: f64 = 28.0;
pub const GAP: f64 = 14.0;

/// Something the user types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Every,
    Length,
    Snoozes,
    BlinkEvery,
    PostureEvery,
    /// A place in `MESSAGES`.
    Words(usize),
    StartScript,
    EndScript,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    Long,
    Exercises,
    Strict,
    Hours,
    Hold,
    Sound,
    Blink,
    Posture,
    History,
    Login,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    ClearHistory,
    OpenFile,
}

/// What is on the right of a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Switch(Switch),
    Number(Field, &'static str),
    /// A number with a slider for the common values.
    Slider(Field, &'static str, (f64, f64)),
    Text(Field),
    Style,
    /// Breaks taken, skipped or snoozed.
    Count(usize),
    Button(Button, &'static str),
}

pub struct Row {
    pub name: &'static str,
    /// A short explanation below the name, or empty.
    pub about: &'static str,
    pub value: Value,
}

impl Row {
    /// Long breaks and working hours explain themselves with the values in use.
    pub fn explains_itself(&self) -> bool {
        matches!(self.value, Value::Switch(Switch::Long | Switch::Hours))
    }

    pub fn height(&self) -> f64 {
        if self.about.is_empty() && !self.explains_itself() {
            44.0
        } else {
            56.0
        }
    }
}

pub struct Card {
    pub heading: &'static str,
    pub rows: Vec<Row>,
}

pub struct Page {
    pub title: &'static str,
    pub cards: Vec<Card>,
}

fn row(name: &'static str, about: &'static str, value: Value) -> Row {
    Row { name, about, value }
}

fn card(heading: &'static str, rows: Vec<Row>) -> Card {
    Card { heading, rows }
}

pub fn pages() -> Vec<Page> {
    use Value::*;
    let switch = |name, about, which| row(name, about, Switch(which));
    let words = |name, n| row(name, "", Text(Field::Words(n)));
    let lines = |first: usize| {
        // The reminder before a break is a countdown in the menu bar, without words.
        vec![words("First line", first), words("Second line", first + 1)]
    };
    use self::Switch as S;
    vec![
        Page {
            title: "Breaks",
            cards: vec![
                card(
                    "",
                    vec![
                        row(
                            "Take a break every",
                            "",
                            Slider(Field::Every, "minutes", (1.0, 120.0)),
                        ),
                        row("Rest for", "", Slider(Field::Length, "seconds", (5.0, 300.0))),
                        row("Show it as", "", Style),
                        switch("Play a sound when a break ends", "", S::Sound),
                    ],
                ),
                card(
                    "Long breaks",
                    vec![
                        switch("Take long breaks", "", S::Long),
                        switch(
                            "Guide me through eye exercises",
                            "Follow the eye on the screen during long breaks.",
                            S::Exercises,
                        ),
                    ],
                ),
            ],
        },
        Page {
            title: "Limits",
            cards: vec![card(
                "",
                vec![
                    switch("Wait while something is fullscreen", "", S::Hold),
                    switch("Only during working hours", "", S::Hours),
                    row(
                        "Snoozes for the same break",
                        "0 means as often as you like.",
                        Number(Field::Snoozes, ""),
                    ),
                    switch(
                        "Strict mode",
                        "Hides Snooze and Skip. Holding Esc for 5 seconds still gets you out.",
                        S::Strict,
                    ),
                ],
            )],
        },
        Page {
            title: "Reminders",
            cards: vec![card(
                "Small notes between breaks",
                vec![
                    switch(
                        "Remind me to blink",
                        "A note in the corner that goes away by itself.",
                        S::Blink,
                    ),
                    row("Blink note every", "", Number(Field::BlinkEvery, "minutes")),
                    switch(
                        "Remind me to sit up",
                        "The same kind of note, for your posture.",
                        S::Posture,
                    ),
                    row("Posture note every", "", Number(Field::PostureEvery, "minutes")),
                ],
            )],
        },
        Page {
            title: "Words",
            cards: vec![
                card("Short breaks", lines(0)),
                card("Long breaks", lines(3)),
                card("Small notes", vec![words("Blink", 6), words("Posture", 7)]),
            ],
        },
        Page {
            title: "History",
            cards: vec![
                card(
                    "",
                    vec![switch(
                        "Keep a history of my breaks",
                        "Stays on this Mac and is never sent anywhere.",
                        S::History,
                    )],
                ),
                card(
                    "Last 7 days",
                    vec![
                        row("Breaks taken", "", Count(0)),
                        row("Skipped", "", Count(1)),
                        row("Snoozed", "", Count(2)),
                        row(
                            "Start over",
                            "",
                            Button(self::Button::ClearHistory, "Delete history\u{2026}"),
                        ),
                    ],
                ),
            ],
        },
        Page {
            title: "General",
            cards: vec![
                card("", vec![switch("Start when I sign in", "", S::Login)]),
                card(
                    "For technical users",
                    vec![
                        row(
                            "When a break starts",
                            "Program or script to run",
                            Text(Field::StartScript),
                        ),
                        row(
                            "When a break ends",
                            "Program or script to run",
                            Text(Field::EndScript),
                        ),
                        row(
                            "Settings file",
                            "Explains every setting, such as working hours.",
                            Button(self::Button::OpenFile, "Open file"),
                        ),
                    ],
                ),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_form::MESSAGES;

    #[test]
    fn every_page_ends_above_the_status_line() {
        for page in pages() {
            let heading = |c: &Card| if c.heading.is_empty() { 0.0 } else { HEADING };
            let card = |c: &Card| heading(c) + c.rows.iter().map(Row::height).sum::<f64>();
            let gaps = GAP * (page.cards.len() - 1) as f64;
            let end = TOP + gaps + page.cards.iter().map(card).sum::<f64>();
            assert!(end <= STATUS_TOP - 4.0, "{} ends at {end}", page.title);
        }
    }

    #[test]
    fn every_control_is_there_once_and_nothing_mentions_windows() {
        let rows: Vec<Row> =
            pages().into_iter().flat_map(|p| p.cards).flat_map(|c| c.rows).collect();
        for (n, a) in rows.iter().enumerate() {
            assert!(rows[n + 1..].iter().all(|b| a.value != b.value), "{}", a.name);
            assert!(!format!("{}{}", a.name, a.about).contains("Windows"), "{}", a.name);
        }
        let words = |r: &&Row| matches!(r.value, Value::Text(Field::Words(_)));
        assert_eq!(rows.iter().filter(words).count(), MESSAGES.len() - 2, "all but the reminders");
        let switches = rows.iter().filter(|r| matches!(r.value, Value::Switch(_)));
        assert_eq!(switches.count(), 10);
    }
}
