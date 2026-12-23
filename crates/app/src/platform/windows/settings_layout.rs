//! Where everything in the settings window goes: seven pages of cards, as in Windows' own
//! settings. A row has its name on the left, with a short explanation, and its value on the right.
use windows_sys::Win32::UI::{Controls::*, WindowsAndMessaging::*};

/// Client area before display scaling.
pub const SIZE: (i32, i32) = (760, 612);
/// Width of the list of pages on the left.
pub const SIDE: i32 = 190;

pub const NAV: u16 = 90;
pub const EVERY_BAR: u16 = 100;
pub const EVERY: u16 = 101;
pub const LENGTH_BAR: u16 = 102;
pub const LENGTH: u16 = 103;
pub const FULLSCREEN: u16 = 104;
pub const POPUP: u16 = 105;
pub const SNOOZES: u16 = 106;
/// Eight boxes in the order of `MESSAGES`.
pub const WORDS: u16 = 110;
pub const HOLD: u16 = 120;
pub const PAUSE: u16 = 121;
pub const APPS: u16 = 122;
pub const ADD_APP: u16 = 123;
pub const CALLS: u16 = 124;
pub const VIDEOS: u16 = 125;
pub const QUIET: u16 = 126;
pub const LONG: u16 = 130;
pub const HOURS: u16 = 131;
pub const STRICT: u16 = 133;
pub const LOGIN: u16 = 134;
pub const UPDATES: u16 = 135;
pub const EXERCISES: u16 = 136;
pub const STATUS: u16 = 140;
pub const OPEN_FILE: u16 = 141;
pub const BLINK: u16 = 150;
pub const BLINK_EVERY: u16 = 151;
pub const POSTURE: u16 = 152;
pub const POSTURE_EVERY: u16 = 153;
pub const PAUSE_KEYS: u16 = 154;
pub const BREAK_KEYS: u16 = 155;
pub const BLUR: u16 = 160;
pub const OWN_PICTURE: u16 = 161;
pub const PICK_PICTURE: u16 = 162;
pub const PICTURE_NAME: u16 = 163;
pub const NO_SOUND: u16 = 164;
pub const WINDOWS_SOUND: u16 = 165;
pub const OWN_SOUND: u16 = 166;
pub const PICK_SOUND: u16 = 167;
pub const PLAY: u16 = 168;
pub const SOUND_NAME: u16 = 169;
pub const HISTORY: u16 = 170;
/// Three texts: taken, skipped and snoozed.
pub const COUNTS: u16 = 171;
pub const CLEAR_HISTORY: u16 = 174;
pub const START_SCRIPT: u16 = 180;
pub const END_SCRIPT: u16 = 181;
pub const NOTE: u16 = 0;

// Values that `windows-sys` leaves out or keeps elsewhere.
const SS_NOPREFIX: u32 = 0x80;
const SS_PATHELLIPSIS: u32 = 0x8000;
const SS_RIGHT: u32 = 2;

pub const PAGES: [&str; 7] =
    ["Breaks", "When to wait", "Reminders", "Words", "Look and sound", "History", "General"];
/// The page of controls that are always there.
pub const EVERYWHERE: usize = usize::MAX;

pub const PLAIN: usize = 0;
pub const TITLE: usize = 1;
pub const HEADING: usize = 2;
pub const SMALL: usize = 3;

pub struct Control {
    pub id: u16,
    pub class: &'static str,
    /// For ticks, a second line is a short explanation.
    pub text: &'static str,
    pub style: u32,
    /// Left, top, width and height before display scaling.
    pub place: Place,
    pub font: usize,
    pub page: usize,
    /// The switch that has to be on for this to show, or `NOTE`.
    pub needs: u16,
}

type Place = (i32, i32, i32, i32);

/// Rows that belong together, from top to bottom.
pub struct Card {
    pub page: usize,
    pub top: i32,
    /// Heights, each with what the row needs, as for a control.
    pub rows: Vec<(i32, u16)>,
}

impl Card {
    /// Heights of the rows that show now.
    pub fn shown(&self, is_on: impl Fn(u16) -> bool) -> Vec<i32> {
        let shows = |needs: u16| needs == NOTE || is_on(needs);
        self.rows.iter().filter(|(_, needs)| shows(*needs)).map(|(height, _)| *height).collect()
    }

    pub fn place(&self, rows: &[i32]) -> Place {
        (CARD_LEFT, self.top, CARD_WIDTH, rows.iter().sum())
    }
}

const CARD_LEFT: i32 = SIDE + 20;
const CARD_WIDTH: i32 = SIZE.0 - CARD_LEFT - 24;
/// Between the edge of a card and what is in it.
pub const PADDING: i32 = 16;
const LEFT: i32 = CARD_LEFT + PADDING;
const RIGHT: i32 = CARD_LEFT + CARD_WIDTH - PADDING;
/// Height of a row with one line, and with an explanation below it.
const ROW: i32 = 44;
const TALL: i32 = 56;

/// The frame around a text box, which is drawn by the window. The box itself is only as high as
/// its text, because Windows does not centre text in a higher one.
pub fn frame_of((x, y, w, h): Place) -> Place {
    (x - 8, y - 5, w + 16, h + 10)
}

const CHECK: u32 = BS_AUTOCHECKBOX as u32 | WS_TABSTOP | WS_GROUP;
const RADIO: u32 = BS_AUTORADIOBUTTON as u32;
const FIRST: u32 = RADIO | WS_GROUP | WS_TABSTOP;
const PUSH: u32 = BS_PUSHBUTTON as u32 | WS_TABSTOP | WS_GROUP;
const EDIT: u32 = ES_AUTOHSCROLL as u32 | WS_TABSTOP | WS_GROUP;
const DIGITS: u32 = EDIT | ES_NUMBER as u32 | ES_RIGHT as u32;
const KEYS: u32 = EDIT | ES_READONLY as u32;
const TEXT: u32 = SS_NOPREFIX | WS_GROUP;

struct Builder {
    all: Vec<Control>,
    cards: Vec<Card>,
    page: usize,
    y: i32,
    needs: u16,
}

impl Builder {
    fn add(&mut self, id: u16, class: &'static str, text: &'static str, style: u32, place: Place) {
        let (page, needs) = (self.page, self.needs);
        self.all.push(Control { id, class, text, style, place, font: PLAIN, page, needs });
    }

    fn text(&mut self, text: &'static str, font: usize, place: Place) {
        self.add(NOTE, "STATIC", text, TEXT, place);
        if let Some(added) = self.all.last_mut() {
            added.font = font;
        }
    }

    fn page(&mut self, page: usize) {
        (self.page, self.y, self.needs) = (page, 16, NOTE);
        self.text(PAGES[page], TITLE, (CARD_LEFT, 16, CARD_WIDTH, 32));
        self.y = 58;
    }

    /// Starts a card, with a heading unless it is empty.
    fn card(&mut self, heading: &'static str) {
        if self.y > 58 {
            self.y += 14;
        }
        if !heading.is_empty() {
            self.text(heading, HEADING, (CARD_LEFT, self.y, CARD_WIDTH, 22));
            self.y += 28;
        }
        self.cards.push(Card { page: self.page, top: self.y, rows: vec![] });
    }

    /// Adds a row to the last card and returns its top.
    fn row(&mut self, height: i32) -> i32 {
        let top = self.y;
        self.y += height;
        if let Some(card) = self.cards.last_mut() {
            card.rows.push((height, self.needs));
        }
        top
    }

    /// A row with a name, for something on the right. The explanation comes first, because
    /// screen readers take the text right before a control as its name.
    fn named(&mut self, name: &'static str, about: &'static str, width: i32) -> i32 {
        if about.is_empty() {
            let y = self.row(ROW);
            self.text(name, PLAIN, (LEFT, y + 12, width, 20));
            return y + ROW / 2;
        }
        let y = self.row(TALL);
        self.text(about, SMALL, (LEFT, y + 30, width, 18));
        self.text(name, PLAIN, (LEFT, y + 9, width, 20));
        y + TALL / 2
    }

    /// A row that is a switch as a whole.
    fn switch(&mut self, id: u16, text: &'static str, height: i32) {
        let y = self.row(height);
        self.add(id, "BUTTON", text, CHECK, (CARD_LEFT + 3, y + 3, CARD_WIDTH - 6, height - 6));
    }

    /// A text box around the middle `y`, with its right edge at `right`.
    fn edit(&mut self, id: u16, style: u32, right: i32, width: i32, y: i32) {
        self.add(id, "EDIT", "", style, (right - width + 8, y - 10, width - 16, 20));
    }

    /// A number box and its unit, at the right end of a row.
    fn number(&mut self, id: u16, unit: &'static str, y: i32) {
        self.edit(id, DIGITS, RIGHT - 62, 56, y);
        self.text(unit, PLAIN, (RIGHT - 54, y - 10, 56, 20));
    }
}

/// Every control, in the order that Tab visits them, and the cards behind them.
pub fn layout() -> (Vec<Control>, Vec<Card>) {
    let mut b = Builder { all: vec![], cards: vec![], page: EVERYWHERE, y: 0, needs: NOTE };
    let pages = (LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32;
    b.add(NAV, "LISTBOX", "Pages", pages | WS_TABSTOP, (10, 16, SIDE - 14, SIZE.1 - 32));

    b.page(0);
    b.card("");
    let bar = TBS_NOTICKS | TBS_BOTH | TBS_FIXEDLENGTH | WS_TABSTOP | WS_GROUP;
    for (name, bar_id, id, unit) in [
        ("Take a break every", EVERY_BAR, EVERY, "minutes"),
        ("Rest for", LENGTH_BAR, LENGTH, "seconds"),
    ] {
        let y = b.named(name, "", 150);
        b.add(bar_id, "msctls_trackbar32", "", bar, (LEFT + 164, y - 14, 200, 28));
        b.number(id, unit, y);
    }
    let y = b.named("Show it as", "", 150);
    b.add(FULLSCREEN, "BUTTON", "Full screen", FIRST, (RIGHT - 210, y - 14, 120, 28));
    b.add(POPUP, "BUTTON", "Popup", RADIO, (RIGHT - 82, y - 14, 88, 28));
    b.card("Long breaks");
    b.switch(LONG, "", TALL);
    let text = "Guide me through eye exercises\nFollow the eye on the screen during long breaks.";
    b.switch(EXERCISES, text, TALL);
    b.card("Limits");
    let y = b.named("Snoozes for the same break", "0 means as often as you like.", 380);
    b.edit(SNOOZES, DIGITS, RIGHT, 56, y);
    let text = "Strict mode\nHides Snooze and Skip. Holding Esc for 5 seconds still gets you out.";
    b.switch(STRICT, text, TALL);
    b.switch(HOURS, "", TALL);

    b.page(1);
    b.card("");
    b.switch(HOLD, "Wait while something is fullscreen", ROW);
    let text =
        "Wait while I am on a call\nAsks Windows if an app is using the microphone. Never listens.";
    b.switch(CALLS, text, TALL);
    let text = "Notice when I am watching a video\nSo you are not counted as away.";
    b.switch(VIDEOS, text, TALL);
    b.switch(QUIET, "Wait while Do Not Disturb is on", ROW);
    b.card("Apps");
    let text =
        "Pause while I use certain apps\nFor games or presenting. Tick any app you have open.";
    b.switch(PAUSE, text, TALL);
    // The rest shows only while that is on. The card is the frame of the list.
    b.needs = PAUSE;
    let list = LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL | LVS_SHOWSELALWAYS;
    let y = b.row(140);
    let place = (LEFT, y + 8, RIGHT - LEFT, 124);
    b.add(APPS, "SysListView32", "Apps", list | WS_TABSTOP, place);
    let y = b.named("Not listed? Pick the app or its shortcut.", "", 320);
    b.add(ADD_APP, "BUTTON", "Add another app\u{2026}", PUSH, (RIGHT - 140, y - 15, 140, 30));

    b.page(2);
    b.card("Small notes between breaks");
    for (tick, text, often, id) in [
        (
            BLINK,
            "Remind me to blink\nA note in the corner that goes away by itself.",
            "Blink note every",
            BLINK_EVERY,
        ),
        (
            POSTURE,
            "Remind me to sit up\nThe same kind of note, for your posture.",
            "Posture note every",
            POSTURE_EVERY,
        ),
    ] {
        b.switch(tick, text, TALL);
        let y = b.named(often, "", 300);
        b.number(id, "minutes", y);
    }
    b.card("Keyboard shortcuts");
    for (name, id) in [("Pause or resume", PAUSE_KEYS), ("Take a break now", BREAK_KEYS)] {
        let about = "Click the box and press the keys. Backspace for none.";
        let y = b.named(name, about, 300);
        b.edit(id, KEYS, RIGHT, 170, y);
    }

    b.page(3);
    let names = ["First line", "Second line", "Reminder 10 s before"];
    let groups = [
        ("Short breaks", &names[..]),
        ("Long breaks", &names[..]),
        ("Small notes", &["Blink", "Posture"]),
    ];
    let mut id = WORDS;
    for (heading, names) in groups {
        b.card(heading);
        for name in names {
            let y = b.row(ROW);
            b.text(name, PLAIN, (LEFT, y + 12, 150, 20));
            b.edit(id, EDIT, RIGHT, 330, y + ROW / 2);
            id += 1;
        }
    }

    b.page(4);
    let file_name = TEXT | SS_PATHELLIPSIS | SS_RIGHT;
    let choice = |b: &mut Builder, id, text, style, width| {
        let y = b.row(ROW);
        b.add(id, "BUTTON", text, style, (LEFT - 6, y + 8, width, 28));
        y + ROW / 2
    };
    b.card("Behind a full screen break");
    choice(&mut b, BLUR, "My screen, blurred", FIRST, 300);
    let y = choice(&mut b, OWN_PICTURE, "My own picture", RADIO, 150);
    b.add(PICTURE_NAME, "STATIC", "", file_name, (LEFT + 160, y - 10, 210, 20));
    b.add(PICK_PICTURE, "BUTTON", "Choose\u{2026}", PUSH, (RIGHT - 100, y - 15, 100, 30));
    b.card("When a break ends");
    choice(&mut b, NO_SOUND, "No sound", FIRST, 300);
    choice(&mut b, WINDOWS_SOUND, "Windows sound", RADIO, 300);
    let y = choice(&mut b, OWN_SOUND, "My own sound", RADIO, 150);
    b.add(SOUND_NAME, "STATIC", "", file_name, (LEFT + 160, y - 10, 150, 20));
    b.add(PLAY, "BUTTON", "Play", PUSH, (RIGHT - 170, y - 15, 60, 30));
    b.add(PICK_SOUND, "BUTTON", "Choose\u{2026}", PUSH, (RIGHT - 100, y - 15, 100, 30));

    b.page(5);
    b.card("");
    let text = "Keep a history of my breaks\nStays on this PC and is never sent anywhere.";
    b.switch(HISTORY, text, TALL);
    b.card("Last 7 days");
    for (n, name) in ["Breaks taken", "Skipped", "Snoozed"].into_iter().enumerate() {
        let y = b.named(name, "", 200);
        let place = (RIGHT - 100, y - 10, 100, 20);
        b.add(COUNTS + n as u16, "STATIC", "", TEXT | SS_RIGHT, place);
    }
    let place = (CARD_LEFT, b.y + 14, 140, 30);
    b.add(CLEAR_HISTORY, "BUTTON", "Delete history\u{2026}", PUSH, place);

    b.page(6);
    b.card("");
    b.switch(LOGIN, "Start when I sign in", ROW);
    let text = "Check for updates once a day\nAsks GitHub for the newest version number.";
    b.switch(UPDATES, text, TALL);
    b.card("For technical users");
    for (name, id) in [("When a break starts", START_SCRIPT), ("When a break ends", END_SCRIPT)] {
        let y = b.named(name, "Program or script to run", 180);
        b.edit(id, EDIT, RIGHT, 300, y);
    }
    let y = b.named("Settings file", "Explains every setting, such as working hours.", 320);
    b.add(OPEN_FILE, "BUTTON", "Open file", PUSH, (RIGHT - 100, y - 15, 100, 30));

    (b.page, b.needs) = (EVERYWHERE, NOTE);
    b.add(STATUS, "STATIC", "", TEXT, (CARD_LEFT, 566, CARD_WIDTH, 36));
    (b.all, b.cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_stay_inside_and_apart() {
        let (all, _) = layout();
        for (n, a) in all.iter().enumerate() {
            let (x, y, w, h) = a.place;
            assert!(x >= 0 && y >= 0 && x + w <= SIZE.0 && y + h <= SIZE.1, "{}", a.text);
            for b in &all[n + 1..] {
                let (bx, by, bw, bh) = b.place;
                if a.page != b.page && a.page != EVERYWHERE && b.page != EVERYWHERE {
                    continue;
                }
                let apart = x + w <= bx || bx + bw <= x || y + h <= by || by + bh <= y;
                assert!(apart, "{} {} touches {} {}", a.id, a.text, b.id, b.text);
            }
        }
    }

    #[test]
    fn values_are_in_one_row_of_a_card() {
        let (all, cards) = layout();
        for c in all.iter().filter(|c| c.page != EVERYWHERE && c.id != NOTE) {
            let (_, y, _, h) = if c.class == "EDIT" { frame_of(c.place) } else { c.place };
            let fits = cards.iter().filter(|card| card.page == c.page).any(|card| {
                let mut top = card.top;
                card.rows.iter().any(|(row, _)| {
                    top += row;
                    y > top - row && y + h < top
                })
            });
            assert!(fits || c.id == CLEAR_HISTORY, "{} {}", c.id, c.text);
        }
    }

    #[test]
    fn the_list_of_apps_shows_only_when_used() {
        let (all, cards) = layout();
        let hidden: Vec<_> = all.iter().filter(|c| c.needs == PAUSE).map(|c| c.id).collect();
        assert_eq!(hidden, [APPS, NOTE, ADD_APP]);
        let card = &cards.iter().rfind(|c| c.page == 1).unwrap();
        assert_eq!((card.shown(|_| false).len(), card.shown(|id| id == PAUSE).len()), (1, 3));
    }

    #[test]
    fn ids_are_unique() {
        let (all, _) = layout();
        let mut ids: Vec<_> = all.iter().map(|c| c.id).filter(|id| *id != NOTE).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }
}
