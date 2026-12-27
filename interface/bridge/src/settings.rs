//! Builds the settings page: values, change history and backups. (FSD module 10)

use logic::ports::Backup;
use logic::settings::{EDITABLE_SETTINGS, SettingKind};
use model::Book;
use serde_json::{Value, json};

/// Entries of the change history shown at once.
const VISIBLE_LOGS: usize = 200;

/// Everything on the settings page.
pub fn settings_page(book: &Book, backups: &[Backup]) -> Value {
    let settings: Vec<Value> = EDITABLE_SETTINGS.iter().filter_map(|rule| {
        let setting = book.settings.iter().find(|setting| setting.key == rule.key)?;
        let kind = match rule.kind {
            SettingKind::Money => "money",
            SettingKind::Percent => "percent",
            SettingKind::Count => "count",
            SettingKind::Text => "text",
        };
        Some(json!({ "key": rule.key, "kind": kind, "value": setting.value, "default_value": setting.default_value, "min": rule.min, "max": rule.max }))
    }).collect();
    let logs: Vec<Value> = book.audit_logs.iter().rev().take(VISIBLE_LOGS).map(|log| json!({ "action": log.action, "detail": log.detail, "created_at": log.created_at })).collect();
    json!({
        "settings": settings, "logs": logs, "log_count": book.audit_logs.len(),
        "backups": backups.iter().map(|backup| json!({ "name": backup.name, "created_at": backup.created_at, "size": backup.size })).collect::<Vec<_>>(),
        "version": env!("CARGO_PKG_VERSION"),
    })
}
