//! Money as whole cents, so sums never drift the way decimals do.

use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub};

/// Cents in one rupiah.
const CENTS_PER_UNIT: i64 = 100;

/// An amount in cents. Plus means money in, minus means money out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Money(pub i64);

impl Money {
    /// No money at all.
    pub const ZERO: Money = Money(0);

    /// Builds an amount from whole rupiah.
    pub fn from_units(units: i64) -> Money {
        Money(units * CENTS_PER_UNIT)
    }

    /// Returns the amount without its sign.
    pub fn abs(self) -> Money {
        Money(self.0.abs())
    }

    /// Reads a number the Indonesian way, for example `1.234,56` or `+50.000`.
    ///
    /// Returns `None` when the text is anything other than one number.
    pub fn parse_indonesian(text: &str) -> Option<Money> {
        parse(text, '.', ',')
    }

    /// Reads a number the English way, for example `1,234.56`.
    ///
    /// Returns `None` when the text is anything other than one number.
    pub fn parse_english(text: &str) -> Option<Money> {
        parse(text, ',', '.')
    }
}

/// Reads one number with the given separators.
///
/// Rules: an optional sign, digits with optional thousand separators, then an
/// optional decimal part of one or two digits. Anything else is refused, because
/// a half-read amount is worse than none.
fn parse(text: &str, thousand: char, decimal: char) -> Option<Money> {
    let text = text.trim();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, cents) = digits.split_once(decimal).unwrap_or((digits, ""));
    let whole: String = whole.chars().filter(|c| *c != thousand).collect();
    let is_number = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() || !is_number(&whole) || !is_number(cents) || cents.len() > 2 {
        return None;
    }
    let units: i64 = whole.parse().ok()?;
    let cents: i64 = format!("{cents:0<2}").parse().ok()?;
    Some(Money(sign * (units.checked_mul(CENTS_PER_UNIT)? + cents)))
}

impl Add for Money {
    type Output = Money;
    /// Adds two amounts.
    fn add(self, other: Money) -> Money {
        Money(self.0 + other.0)
    }
}

impl AddAssign for Money {
    /// Adds an amount in place.
    fn add_assign(&mut self, other: Money) {
        self.0 += other.0;
    }
}

impl Sub for Money {
    type Output = Money;
    /// Takes one amount away from another.
    fn sub(self, other: Money) -> Money {
        Money(self.0 - other.0)
    }
}

impl Neg for Money {
    type Output = Money;
    /// Flips money in to money out and back.
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Sum for Money {
    /// Adds up a list of amounts.
    fn sum<I: Iterator<Item = Money>>(amounts: I) -> Money {
        amounts.fold(Money::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both number styles must land on the same cents.
    #[test]
    fn reads_both_number_styles() {
        assert_eq!(Money::parse_indonesian("+1.234,56"), Some(Money(123_456)));
        assert_eq!(Money::parse_indonesian("-50.000"), Some(Money(-5_000_000)));
        assert_eq!(Money::parse_english("1,234.5"), Some(Money(123_450)));
        for wrong in ["", "-", "Rp5", "1,2,3", "1.234,567"] {
            assert_eq!(Money::parse_indonesian(wrong), None, "{wrong}");
        }
    }
}
