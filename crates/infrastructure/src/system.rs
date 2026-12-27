//! Real ids, time and hashing.

use logic::ports::System;
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds in one day.
const SECONDS_PER_DAY: u64 = 86_400;

/// The operating system's clock and random source.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealSystem;

impl System for RealSystem {
    /// Returns a random UUID, so ids from different computers never clash.
    fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    /// Returns the current UTC time.
    fn now(&self) -> String {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or_default();
        format_utc(seconds)
    }

    /// Hashes bytes with SHA-256.
    fn sha256(&self, bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Writes Unix seconds as `2026-12-31T23:59:59Z`.
///
/// Walks through the years and months with the model's own calendar, so the app needs no
/// time zone library. The screen converts to local time.
fn format_utc(seconds: u64) -> String {
    let (mut days, rest) = (seconds / SECONDS_PER_DAY, seconds % SECONDS_PER_DAY);
    let mut month = model::Date { year: 1970, month: 1, day: 1 };
    while days >= u64::from(month.last_of_month().day) {
        days -= u64::from(month.last_of_month().day);
        month = month.first_of_next_month();
    }
    let date = model::Date { day: days as u8 + 1, ..month };
    format!("{date}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known moments, one of them on a leap day.
    #[test]
    fn formats_known_moments() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_709_210_096), "2024-02-29T12:34:56Z");
    }
}
