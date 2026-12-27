//! Module 10: limits and targets the user may change.

use crate::AppError;
use crate::files::add_audit_log;
use crate::ports::System;
use model::{Book, Money};

/// Longest text of a setting.
const MAX_TEXT_LENGTH: usize = 300;

/// What the value of a setting means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    /// Rupiah, stored in cents.
    Money,
    /// Whole percent.
    Percent,
    /// A plain count.
    Count,
    /// Free text.
    Text,
}

/// A setting the user may change. The others are kept by the app itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditableSetting {
    /// Key in the table.
    pub key: &'static str,
    /// Meaning of the value.
    pub kind: SettingKind,
    /// Smallest value, in the unit the user types.
    pub min: i64,
    /// Largest value, in the unit the user types.
    pub max: i64,
}

/// Every setting on the screen, in its order.
pub const EDITABLE_SETTINGS: [EditableSetting; 10] = [
    EditableSetting { key: "min_saving_ratio", kind: SettingKind::Percent, min: 1, max: 90 },
    EditableSetting { key: "max_need_ratio", kind: SettingKind::Percent, min: 10, max: 100 },
    EditableSetting { key: "emergency_fund_months", kind: SettingKind::Count, min: 1, max: 24 },
    EditableSetting { key: "max_untracked_ratio", kind: SettingKind::Percent, min: 0, max: 100 },
    EditableSetting { key: "event_note_min_amount", kind: SettingKind::Money, min: 1, max: 1_000_000_000 },
    EditableSetting { key: "review_min_amount", kind: SettingKind::Money, min: 0, max: 1_000_000_000 },
    EditableSetting { key: "max_dashboard_members", kind: SettingKind::Count, min: 2, max: 12 },
    EditableSetting { key: "wallet_names", kind: SettingKind::Text, min: 0, max: 0 },
    EditableSetting { key: "max_upload_size_mb", kind: SettingKind::Count, min: 1, max: 200 },
    EditableSetting { key: "backup_keep_count", kind: SettingKind::Count, min: 1, max: 200 },
];

/// Changes a setting. (FSD 10.2, `save_setting`)
///
/// # Errors
/// Refuses unknown settings, unreadable numbers and numbers outside the sensible range.
pub fn save_setting(book: &mut Book, system: &dyn System, key: &str, value: &str) -> Result<(), AppError> {
    let rule = EDITABLE_SETTINGS.iter().find(|setting| setting.key == key).ok_or(AppError::new("setting_not_found"))?;
    let value = value.trim();
    let stored = if rule.kind == SettingKind::Text {
        if value.is_empty() || value.chars().count() > MAX_TEXT_LENGTH {
            return Err(AppError::new("invalid_setting"));
        }
        value.to_string()
    } else {
        let digits = value.to_lowercase().replace([' ', '.', '%'], "");
        let number: i64 = digits.trim_start_matches("rp").parse().map_err(|_| AppError::new("invalid_setting"))?;
        if number < rule.min || number > rule.max {
            return Err(AppError::new("setting_out_of_range"));
        }
        if rule.kind == SettingKind::Money { Money::from_units(number).0.to_string() } else { number.to_string() }
    };
    write_setting(book, system, key, Some(stored))
}

/// Puts a setting back to its first value. (FSD 10.2, `reset_setting`)
///
/// # Errors
/// Refuses unknown settings.
pub fn reset_setting(book: &mut Book, system: &dyn System, key: &str) -> Result<(), AppError> {
    write_setting(book, system, key, None)
}

/// Stores a value, or the first one when none is given.
fn write_setting(book: &mut Book, system: &dyn System, key: &str, value: Option<String>) -> Result<(), AppError> {
    let setting = book.settings.iter_mut().find(|setting| setting.key == key).ok_or(AppError::new("setting_not_found"))?;
    let action = if value.is_some() { "setting_saved" } else { "setting_reset" };
    setting.value = value.unwrap_or_else(|| setting.default_value.clone());
    add_audit_log(book, system, action, key);
    Ok(())
}
