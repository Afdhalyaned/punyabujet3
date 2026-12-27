//! Feature 5.2: correct transactions and turn corrections into rules.
//!
//! Statement rows are never changed. A correction is stored next to them, under the hash of the
//! row, so it survives voiding and uploading the same file again.

use crate::AppError;
use crate::categories::find_category;
use crate::files::add_audit_log;
use crate::ports::System;
use crate::posting::rules::find_matching_lines;
use crate::rule_list::add_first_rule;
use model::{Book, Date, PostingOverride, PostingRule};

/// Shortest keyword of a rule. Shorter ones would fit almost everything.
pub const MIN_KEYWORD_LENGTH: usize = 3;

/// Which transactions to correct: hash and twin number of each.
pub type TransactionKeys = [(String, u32)];

/// New values. `None` leaves the old value as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Correction {
    /// Category id.
    pub category_id: Option<String>,
    /// `monthly`, `occasional`, or empty to follow the category.
    pub frequency: Option<String>,
    /// Month such as `2026-12`, or empty for the month of the payment.
    pub period: Option<String>,
    /// Note. Empty removes the bank's own note, too.
    pub note: Option<String>,
}

/// A rule the user makes from a transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleDraft {
    /// Text to look for.
    pub keyword: String,
    /// `in` or `out`.
    pub direction: String,
    /// Resulting category.
    pub category_id: String,
}

/// Corrects one or many transactions and marks them as checked. (FSD 5.2, `save_override`)
///
/// # Errors
/// Refuses an unknown category, a wrong month, or an empty list.
pub fn save_overrides(book: &mut Book, system: &dyn System, keys: &TransactionKeys, correction: &Correction) -> Result<(), AppError> {
    if keys.is_empty() {
        return Err(AppError::new("nothing_selected"));
    }
    if let Some(id) = &correction.category_id {
        find_category(book, id)?;
    }
    if correction.period.as_ref().is_some_and(|period| !period.is_empty() && Date::parse_period(period).is_none()) {
        return Err(AppError::new("invalid_period"));
    }
    for (key, occurrence) in keys {
        let item = ensure_override(book, system, key, *occurrence);
        if correction.category_id.is_some() {
            item.ledger_account_id.clone_from(&correction.category_id);
            item.is_provisional = false;
        }
        if let Some(note) = &correction.note {
            item.is_note_cleared = note.is_empty();
        }
        for (target, value) in [(&mut item.frequency, &correction.frequency), (&mut item.period, &correction.period), (&mut item.note, &correction.note)] {
            if let Some(value) = value {
                target.clone_from(value);
            }
        }
        item.is_reviewed = true;
    }
    add_audit_log(book, system, "transactions_corrected", &keys.len().to_string());
    Ok(())
}

/// Accepts the current category of some transactions. (FSD 6.2, `mark_reviewed`)
///
/// # Errors
/// Refuses an empty list.
pub fn mark_reviewed(book: &mut Book, system: &dyn System, keys: &TransactionKeys) -> Result<(), AppError> {
    save_overrides(book, system, keys, &Correction::default())
}

/// Removes corrections, so the rules decide again. (FSD 5.2, `clear_override`)
pub fn clear_overrides(book: &mut Book, system: &dyn System, keys: &TransactionKeys) {
    book.posting_overrides.retain(|item| !keys.contains(&(item.dedup_key.clone(), item.occurrence)));
    add_audit_log(book, system, "corrections_cleared", &keys.len().to_string());
}

/// Counts the statement rows a new rule would fit. (FSD 2.5)
pub fn count_rule_matches(book: &Book, draft: &RuleDraft) -> usize {
    if draft.keyword.trim().is_empty() { 0 } else { find_matching_lines(book, &build_rule(draft)).len() }
}

/// Makes a rule for similar transactions. (FSD 5.2, `create_rule_from_override`)
///
/// Rules: a rule with the same keyword and direction gets the new category. A new rule is tried
/// before all others, because it is the user's latest word.
///
/// # Errors
/// Refuses a short keyword or an unknown category.
pub fn create_rule(book: &mut Book, system: &dyn System, draft: &RuleDraft) -> Result<(), AppError> {
    let keyword = draft.keyword.trim();
    if keyword.chars().count() < MIN_KEYWORD_LENGTH {
        return Err(AppError::new("keyword_too_short"));
    }
    find_category(book, &draft.category_id)?;
    let is_same = |rule: &PostingRule| rule.origin == "user" && rule.keyword.eq_ignore_ascii_case(keyword) && rule.direction == draft.direction && rule.note_keyword.is_empty() && rule.amount.is_none() && rule.bank_account_number_id.is_none() && rule.bank_id.is_none();
    book.posting_rules.retain(|rule| !is_same(rule));
    add_first_rule(book, system, build_rule(draft));
    Ok(())
}

/// Fills in the conditions a quick rule does not ask for.
fn build_rule(draft: &RuleDraft) -> PostingRule {
    PostingRule { keyword: draft.keyword.trim().to_string(), match_type: "prefix".to_string(), direction: draft.direction.clone(), ledger_account_id: draft.category_id.clone(), ..PostingRule::default() }
}

/// Finds or starts the correction of one transaction.
pub(crate) fn ensure_override<'a>(book: &'a mut Book, system: &dyn System, key: &str, occurrence: u32) -> &'a mut PostingOverride {
    let position = book.posting_overrides.iter().position(|item| item.dedup_key == key && item.occurrence == occurrence).unwrap_or_else(|| {
        book.posting_overrides.push(PostingOverride { id: system.new_id(), dedup_key: key.to_string(), occurrence, ..PostingOverride::default() });
        book.posting_overrides.len() - 1
    });
    let item = &mut book.posting_overrides[position];
    item.updated_at = system.now();
    item
}
