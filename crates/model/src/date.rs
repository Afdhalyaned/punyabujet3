//! Calendar dates without clock or time zone. Bank statements only print local dates.

use std::fmt;

/// Month names as printed by the supported banks, paired with their number.
/// Lookup uses the first three letters, so only names that differ there are listed.
pub const MONTH_NAMES: [(&str, u8); 17] = [
    ("jan", 1), ("feb", 2), ("mar", 3), ("apr", 4), ("may", 5), ("mei", 5), ("jun", 6), ("jul", 7),
    ("aug", 8), ("agu", 8), ("agt", 8), ("sep", 9), ("oct", 10), ("okt", 10), ("nov", 11), ("dec", 12), ("des", 12),
];

/// One calendar day. Ordering follows the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// Four-digit year.
    pub year: i32,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day of the month, from 1.
    pub day: u8,
}

impl Date {
    /// Builds a date, or `None` when that day does not exist.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let is_real = (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month);
        is_real.then_some(Date { year, month, day })
    }

    /// Reads `2026-12-31`.
    pub fn parse_iso(text: &str) -> Option<Date> {
        let mut parts = text.split('-');
        let date = Date::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        if parts.next().is_some() { None } else { date }
    }

    /// Builds a date from printed parts such as `31`, `Desember`, `2026`.
    ///
    /// Two-digit years belong to this century, because no supported statement is older.
    pub fn from_parts(day: &str, month_name: &str, year: &str) -> Option<Date> {
        let year: i32 = year.parse().ok()?;
        Date::new(if year < 100 { 2000 + year } else { year }, month_number(month_name)?, day.parse().ok()?)
    }

    /// Returns the first day of this date's month.
    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }

    /// Returns the last day of this date's month.
    pub fn last_of_month(self) -> Date {
        Date { day: days_in_month(self.year, self.month), ..self }
    }

    /// Returns the following day.
    pub fn next_day(self) -> Date {
        if self.day < days_in_month(self.year, self.month) {
            Date { day: self.day + 1, ..self }
        } else {
            self.first_of_next_month()
        }
    }

    /// Returns the day before.
    pub fn previous_day(self) -> Date {
        if self.day > 1 { Date { day: self.day - 1, ..self } } else { self.previous_month().last_of_month() }
    }

    /// Counts the days since 1 January 1970, for measuring distances.
    pub fn day_number(self) -> i64 {
        // Counting years from March puts the leap day at the end of the year.
        let shifted = (i64::from(self.month) + 9) % 12;
        let year = i64::from(self.year) - shifted / 10;
        365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (shifted * 306 + 5) / 10 + i64::from(self.day) - 719_469
    }

    /// Reads a month such as `2026-12` as its first day.
    pub fn parse_period(text: &str) -> Option<Date> {
        Date::parse_iso(&format!("{text}-01"))
    }

    /// Returns the first day of the following month.
    pub fn first_of_next_month(self) -> Date {
        let (year, month) = if self.month == 12 { (self.year + 1, 1) } else { (self.year, self.month + 1) };
        Date { year, month, day: 1 }
    }

    /// Returns the same day one month earlier, held back to that month's last day.
    pub fn previous_month(self) -> Date {
        let (year, month) = if self.month == 1 { (self.year - 1, 12) } else { (self.year, self.month - 1) };
        Date { year, month, day: self.day.min(days_in_month(year, month)) }
    }

    /// Returns the month as `2026-12`, the format of the `period` columns.
    pub fn period(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }
}

impl fmt::Display for Date {
    /// Writes the date as `2026-12-31`, which also sorts correctly as text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Counts the days in a month, leap years included.
fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Finds the month number of an Indonesian or English month name, long or short.
fn month_number(name: &str) -> Option<u8> {
    let start: String = name.chars().take(3).collect::<String>().to_lowercase();
    MONTH_NAMES.iter().find(|(short, _)| *short == start).map(|(_, number)| *number)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Printed names, short years and month ends must all resolve.
    #[test]
    fn handles_printed_dates_and_month_ends() {
        assert_eq!(Date::from_parts("31", "Desember", "2026").unwrap().to_string(), "2026-12-31");
        assert_eq!(Date::from_parts("17", "Agu", "26"), Date::new(2026, 8, 17));
        assert_eq!(Date::new(2026, 2, 29), None);
        assert_eq!(Date::new(2026, 12, 31).unwrap().next_day(), Date::new(2027, 1, 1).unwrap());
        assert_eq!(Date::new(2024, 3, 1).unwrap().previous_day(), Date::new(2024, 2, 29).unwrap());
        assert_eq!((Date::new(1970, 1, 1).unwrap().day_number(), Date::new(2026, 12, 26).unwrap().day_number()), (0, 20_813));
        assert_eq!(Date::new(2026, 3, 31).unwrap().previous_month(), Date::new(2026, 2, 28).unwrap());
    }
}
