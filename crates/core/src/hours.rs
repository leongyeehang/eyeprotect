/// Local wall-clock time. `weekday` counts from Monday = 0, `minute` from midnight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalTime {
    pub weekday: u8,
    pub minute: u16,
}

/// `start` and `end` are minutes from midnight. A shift may cross midnight;
/// it then belongs to the day it starts on. Equal times mean all day.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkingHours {
    pub enabled: bool,
    pub days: [bool; 7],
    pub start: u16,
    pub end: u16,
}

impl WorkingHours {
    pub fn contains(&self, t: LocalTime) -> bool {
        if !self.enabled {
            return true;
        }
        let today = self.days[usize::from(t.weekday % 7)];
        let yesterday = self.days[usize::from((t.weekday + 6) % 7)];
        if self.start == self.end {
            today
        } else if self.start < self.end {
            today && (self.start..self.end).contains(&t.minute)
        } else {
            (today && t.minute >= self.start) || (yesterday && t.minute < self.end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hours(start: u16, end: u16) -> WorkingHours {
        let days = [true, true, true, true, true, false, false];
        WorkingHours { enabled: true, days, start, end }
    }
    fn at(weekday: u8, hour: u16, minute: u16) -> LocalTime {
        LocalTime { weekday, minute: hour * 60 + minute }
    }

    #[test]
    fn day_shift_includes_start_and_excludes_end() {
        let h = hours(9 * 60, 17 * 60 + 30);
        assert!(h.contains(at(0, 9, 0)));
        assert!(h.contains(at(0, 17, 29)));
        assert!(!h.contains(at(0, 17, 30)));
        assert!(!h.contains(at(5, 10, 0)));
    }

    #[test]
    fn night_shift_belongs_to_the_day_it_starts() {
        let h = hours(22 * 60, 6 * 60);
        assert!(h.contains(at(4, 23, 0)));
        assert!(h.contains(at(5, 5, 59)));
        assert!(!h.contains(at(5, 23, 0)));
        assert!(!h.contains(at(0, 5, 0)));
    }

    #[test]
    fn equal_times_mean_all_day() {
        let h = hours(540, 540);
        assert!(h.contains(at(0, 0, 0)));
        assert!(h.contains(at(4, 23, 59)));
        assert!(!h.contains(at(5, 12, 0)));
    }

    #[test]
    fn disabled_always_contains() {
        let h = WorkingHours { enabled: false, ..hours(540, 600) };
        assert!(h.contains(at(6, 3, 0)));
    }
}
