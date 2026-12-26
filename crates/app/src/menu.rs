//! The tray menu as plain data, so every system shows the same one.
use crate::update::Version;
use eyeprotect_core::{
    engine::State,
    settings::{Change, Settings},
};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    TakeBreak,
    Snooze,
    Skip,
    Change(Change),
    PauseHour,
    PauseUntilResumed,
    Resume,
    OpenSettings,
    Reload,
    StartAtLogin(bool),
    CheckForUpdates,
    Update(Version),
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Text that cannot be clicked.
    Label(String),
    Button {
        text: String,
        action: Action,
        checked: bool,
    },
    Submenu {
        text: String,
        items: Vec<Item>,
    },
    Separator,
}

pub struct MenuView<'a> {
    pub state: State,
    pub until_break: Option<Duration>,
    pub settings: &'a Settings,
    /// Something is wrong with the program itself.
    pub trouble: Option<&'a str>,
    pub error: Option<&'a str>,
    /// What breaks are waiting for, such as the name of an app.
    pub reason: Option<&'a str>,
    pub starts_at_login: bool,
    pub can_snooze: bool,
    /// A newer version, if one is known.
    pub update: Option<Version>,
}

pub fn status(state: State, until_break: Option<Duration>, reason: Option<&str>) -> String {
    match state {
        State::Working => {
            let left = until_break.unwrap_or_default().as_secs().div_ceil(60).max(1);
            format!("Next break in {left} min")
        }
        State::Warning { .. } | State::Cooldown { .. } => "Break starting".into(),
        State::Break { .. } => "On a break".into(),
        State::Held => format!("Held: {}", reason.unwrap_or("fullscreen app")),
        State::Away => "Away".into(),
        State::AppPaused => format!("Paused: {}", reason.unwrap_or("chosen app")),
        State::Paused { .. } => "Paused".into(),
        State::OffHours => "Outside working hours".into(),
    }
}

pub fn build(v: &MenuView) -> Vec<Item> {
    let mut items = vec![];
    if let Some(version) = v.update {
        items.push(button(&format!("Update to {version}"), Action::Update(version)));
        items.push(Item::Separator);
    }
    if let Some(trouble) = v.trouble {
        items.push(Item::Label(trouble.into()));
    }
    if let Some(error) = v.error {
        items.push(Item::Label(format!("Settings problem: {error}")));
    }
    items.push(Item::Label(status(v.state, v.until_break, v.reason)));
    if !matches!(v.state, State::Break { .. }) {
        items.push(button("Take a break now", Action::TakeBreak));
    }
    let due = matches!(v.state, State::Warning { .. } | State::Held | State::Cooldown { .. });
    if due && v.can_snooze {
        items.push(button("Snooze 5 min", Action::Snooze));
    }
    if due && !v.settings.strict {
        items.push(button("Skip this break", Action::Skip));
    }
    items.push(match v.state {
        State::Paused { .. } => button("Resume", Action::Resume),
        _ => Item::Submenu {
            text: "Pause".into(),
            items: vec![
                button("For 1 hour", Action::PauseHour),
                button("Until resumed", Action::PauseUntilResumed),
            ],
        },
    });
    items.push(Item::Separator);
    items.push(Item::Submenu {
        text: "Break every".into(),
        items: frequencies(v.settings.break_every),
    });
    items.push(Item::Separator);
    items.push(Item::Button {
        text: "Start when I sign in".into(),
        action: Action::StartAtLogin(!v.starts_at_login),
        checked: v.starts_at_login,
    });
    if v.update.is_none() {
        items.push(button("Check for updates", Action::CheckForUpdates));
    }
    items.push(button("Settings", Action::OpenSettings));
    items.push(button("Quit", Action::Quit));
    items
}

/// The menu as program arguments, for the helper process that shows it.
pub fn to_lines(items: &[Item]) -> Vec<String> {
    let mut lines = vec![];
    for item in items {
        match item {
            Item::Separator => lines.push("separator:".into()),
            Item::Label(text) => lines.push(format!("label:{text}")),
            Item::Button { text, checked: false, .. } => lines.push(format!("button:{text}")),
            Item::Button { text, checked: true, .. } => lines.push(format!("ticked:{text}")),
            Item::Submenu { text, items } => {
                lines.push(format!("submenu:{text}"));
                lines.extend(to_lines(items));
                lines.push("end:".into());
            }
        }
    }
    lines
}

/// The action of a button, counting from 1 in the order of `to_lines`.
pub fn action_at(items: &[Item], number: usize) -> Option<Action> {
    fn collect<'a>(items: &'a [Item], out: &mut Vec<&'a Action>) {
        for item in items {
            match item {
                Item::Button { action, .. } => out.push(action),
                Item::Submenu { items, .. } => collect(items, out),
                _ => {}
            }
        }
    }
    let mut actions = vec![];
    collect(items, &mut actions);
    actions.get(number.checked_sub(1)?).map(|a| (*a).clone())
}

fn button(text: &str, action: Action) -> Item {
    Item::Button { text: text.into(), action, checked: false }
}

/// Every five minutes up to an hour, plus the current value if it lies in between.
fn frequencies(current: Duration) -> Vec<Item> {
    let mut choices: Vec<_> = (1..=12).map(|n| Duration::from_secs(n * 300)).collect();
    if let Err(place) = choices.binary_search(&current) {
        choices.insert(place, current);
    }
    let item = |every: Duration| Item::Button {
        text: format!("{} min", every.as_secs() / 60),
        action: Action::Change(Change::BreakEvery(every)),
        checked: every == current,
    };
    choices.into_iter().map(item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eyeprotect_core::engine::BreakKind;

    const fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }
    const WARNING: State = State::Warning { until: secs(0), kind: BreakKind::Short };

    fn menu(state: State, settings: &Settings) -> Vec<Item> {
        build(&MenuView {
            state,
            until_break: None,
            settings,
            trouble: None,
            error: None,
            reason: None,
            starts_at_login: false,
            can_snooze: !settings.strict,
            update: None,
        })
    }
    /// The (text, checked) pairs of a submenu.
    fn submenu(items: &[Item], name: &str) -> Vec<(String, bool)> {
        let found = items.iter().find_map(|i| match i {
            Item::Submenu { text, items } if text == name => Some(items),
            _ => None,
        });
        let entry = |i: &Item| match i {
            Item::Button { text, checked, .. } => (text.clone(), *checked),
            Item::Label(text) => (text.clone(), true),
            other => panic!("unexpected {other:?}"),
        };
        found.unwrap_or_else(|| panic!("no submenu {name}")).iter().map(entry).collect()
    }
    fn has(items: &[Item], wanted: &Action) -> bool {
        items.iter().any(|i| match i {
            Item::Button { action, .. } => action == wanted,
            Item::Submenu { items, .. } => has(items, wanted),
            _ => false,
        })
    }

    #[test]
    fn frequency_goes_up_in_fives_with_the_default_checked() {
        let items = menu(State::Working, &Settings::default());
        let expected: Vec<_> = (1..=12).map(|n| (format!("{} min", n * 5), n * 5 == 20)).collect();
        assert_eq!(submenu(&items, "Break every"), expected);
        let ten = Change::BreakEvery(secs(600));
        assert!(has(&items, &Action::Change(ten)));
    }

    #[test]
    fn exact_frequency_is_shown() {
        let settings = Settings { break_every: secs(23 * 60), ..Settings::default() };
        let entries = submenu(&menu(State::Working, &settings), "Break every");
        let checked: Vec<_> = entries.iter().filter(|e| e.1).map(|e| e.0.as_str()).collect();
        assert_eq!(checked, ["23 min"]);
    }

    #[test]
    fn snooze_and_skip_only_when_due() {
        let normal = Settings::default();
        let strict = Settings { strict: true, ..Settings::default() };
        for state in [WARNING, State::Held, State::Cooldown { until: secs(0) }] {
            for action in [Action::Snooze, Action::Skip] {
                assert!(has(&menu(state, &normal), &action), "{state:?}");
                assert!(!has(&menu(state, &strict), &action), "{state:?}");
            }
        }
        for state in [State::Working, State::Away, State::Break { kind: BreakKind::Short }] {
            assert!(!has(&menu(state, &normal), &Action::Skip), "{state:?}");
        }
    }

    #[test]
    fn pause_becomes_resume() {
        let s = Settings::default();
        let working = menu(State::Working, &s);
        assert!(has(&working, &Action::PauseHour) && has(&working, &Action::PauseUntilResumed));
        assert!(!has(&working, &Action::Resume));
        let paused = menu(State::Paused { until: None }, &s);
        assert!(has(&paused, &Action::Resume) && !has(&paused, &Action::PauseHour));
    }

    #[test]
    fn helper_answers_lead_to_the_right_action() {
        let items = menu(State::Held, &Settings::default());
        let lines = to_lines(&items);
        let is_button = |l: &&String| l.starts_with("button:") || l.starts_with("ticked:");
        let buttons: Vec<_> = lines.iter().filter(is_button).collect();
        let number = |text: &str| buttons.iter().position(|l| *l == text).unwrap() + 1;
        for (text, action) in [
            ("button:Take a break now", Action::TakeBreak),
            ("button:Until resumed", Action::PauseUntilResumed),
            ("ticked:20 min", Action::Change(Change::BreakEvery(secs(1200)))),
            ("button:Quit", Action::Quit),
        ] {
            assert_eq!(action_at(&items, number(text)), Some(action));
        }
        assert_eq!(action_at(&items, 0), None);
        assert_eq!(action_at(&items, buttons.len() + 1), None);
        let count = |start: &str| lines.iter().filter(|l| l.starts_with(start)).count();
        assert_eq!((count("submenu:"), count("end:")), (2, 2));
    }

    #[test]
    fn menu_stays_short() {
        let items = menu(State::Working, &Settings::default());
        assert_eq!(items.iter().filter(|i| **i != Item::Separator).count(), 8);
        assert!(has(&items, &Action::Quit) && has(&items, &Action::OpenSettings));
    }

    #[test]
    fn start_at_login_is_one_click_and_shows_its_state() {
        let settings = Settings::default();
        for on in [false, true] {
            let items = build(&MenuView {
                state: State::Working,
                until_break: None,
                settings: &settings,
                trouble: None,
                error: None,
                reason: None,
                starts_at_login: on,
                can_snooze: true,
                update: None,
            });
            let expected = Item::Button {
                text: "Start when I sign in".into(),
                action: Action::StartAtLogin(!on),
                checked: on,
            };
            assert!(items.contains(&expected), "{items:?}");
        }
    }

    #[test]
    fn a_known_update_replaces_the_check() {
        let settings = Settings::default();
        let build = |update| {
            build(&MenuView {
                state: State::Working,
                until_break: None,
                settings: &settings,
                trouble: None,
                error: None,
                reason: None,
                starts_at_login: false,
                can_snooze: true,
                update,
            })
        };
        let newer = Version::parse("9.0.1").unwrap();
        let items = build(Some(newer));
        assert_eq!(items[0], button("Update to 9.0.1", Action::Update(newer)));
        assert!(!has(&items, &Action::CheckForUpdates));
        assert!(build(None).contains(&button("Check for updates", Action::CheckForUpdates)));
    }

    #[test]
    fn error_comes_first() {
        let settings = Settings::default();
        let error = Some("strict must be true or false");
        let v = MenuView {
            state: State::Working,
            until_break: None,
            settings: &settings,
            trouble: None,
            error,
            reason: None,
            starts_at_login: false,
            can_snooze: true,
            update: None,
        };
        let expected = "Settings problem: strict must be true or false";
        assert_eq!(build(&v)[0], Item::Label(expected.into()));
    }

    #[test]
    fn status_text() {
        for (state, left, text) in [
            (State::Working, Some(secs(11 * 60 + 1)), "Next break in 12 min"),
            (State::Working, Some(secs(20)), "Next break in 1 min"),
            (WARNING, Some(secs(5)), "Break starting"),
            (State::Cooldown { until: secs(0) }, None, "Break starting"),
            (State::Break { kind: BreakKind::Long }, None, "On a break"),
            (State::Held, None, "Held: fullscreen app"),
            (State::Away, None, "Away"),
            (State::Paused { until: None }, None, "Paused"),
            (State::OffHours, None, "Outside working hours"),
        ] {
            assert_eq!(status(state, left, None), text);
        }
        assert_eq!(status(State::AppPaused, None, Some("Zoom")), "Paused: Zoom");
    }
}
