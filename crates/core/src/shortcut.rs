//! Keys that work in any app, such as `Ctrl+Alt+P`.
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// `A` to `Z` or `0` to `9`.
    Letter(char),
    /// F1 to F24.
    Function(u8),
}

impl Shortcut {
    /// Refuses keys that other apps need, such as a letter alone or Ctrl+C.
    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut parts: Vec<_> = text.split('+').map(|p| p.trim().to_ascii_lowercase()).collect();
        let key = Key::parse(&parts.pop()?)?;
        let mut s = Shortcut { ctrl: false, alt: false, shift: false, win: false, key };
        for part in parts {
            let held = match part.as_str() {
                "ctrl" => &mut s.ctrl,
                "alt" => &mut s.alt,
                "shift" => &mut s.shift,
                "win" => &mut s.win,
                _ => return None,
            };
            if std::mem::replace(held, true) {
                return None;
            }
        }
        s.is_safe().then_some(s)
    }

    /// Whether taking these keys away from every other app does no harm. One held key and a
    /// letter is used all over, as in Ctrl+C.
    pub fn is_safe(&self) -> bool {
        let held = [self.ctrl, self.alt, self.win].into_iter().filter(|h| *h).count();
        match self.key {
            Key::Letter(_) => held > 1 || held == 1 && self.shift,
            Key::Function(4) => self.ctrl || self.win,
            Key::Function(n) => n > 12 || held > 0,
        }
    }
}

impl Key {
    fn parse(text: &str) -> Option<Key> {
        let mut letters = text.chars();
        match (letters.next()?, letters.as_str()) {
            (c, "") if c.is_ascii_alphanumeric() => Some(Key::Letter(c.to_ascii_uppercase())),
            ('f', number) if !number.starts_with(['0', '+']) => {
                number.parse().ok().filter(|n| (1..=24).contains(n)).map(Key::Function)
            }
            _ => None,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (held, name) in
            [(self.win, "Win+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")]
        {
            if held {
                f.write_str(name)?;
            }
        }
        match self.key {
            Key::Letter(c) => write!(f, "{c}"),
            Key::Function(n) => write!(f, "F{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_read_back_in_one_style() {
        for (text, shown) in [
            ("ctrl + ALT+p", "Ctrl+Alt+P"),
            ("Shift+Win+7", "Win+Shift+7"),
            ("F13", "F13"),
            ("ctrl+f9", "Ctrl+F9"),
            ("shift+f24", "Shift+F24"),
        ] {
            let keys = Shortcut::parse(text).unwrap();
            assert_eq!(keys.to_string(), shown);
            assert_eq!(Shortcut::parse(shown), Some(keys));
        }
    }

    #[test]
    fn keys_needed_for_typing_are_refused() {
        for text in ["", "P", "Shift+P", "Ctrl", "Ctrl+", "Ctrl+Ctrl+P", "Ctrl+é", "F0", "F25"] {
            assert_eq!(Shortcut::parse(text), None, "{text}");
        }
        // Used everywhere: copy, reload, close, and the display menu of Windows.
        for text in ["Ctrl+C", "F5", "Shift+F10", "Alt+F4", "Alt+Shift+F4", "Win+P"] {
            assert_eq!(Shortcut::parse(text), None, "{text}");
        }
        for text in ["F+1", "Alt+F01", "Hyper+P", "Ctrl+PP"] {
            assert_eq!(Shortcut::parse(text), None, "{text}");
        }
    }
}
