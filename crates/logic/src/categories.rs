//! Feature 2.5, first half: income and expense categories.
//!
//! A category is a bookkeeping account of type `income` or `expense`. One that was joined into
//! another stays behind with `parent_id` pointing at the other, so old Excel files and the
//! built-in rules still find the way.

use crate::AppError;
use crate::dashboard::drop_orphaned_budgets;
use crate::files::add_audit_log;
use crate::masters::checked_name;
use crate::ports::System;
use model::{Book, LedgerAccount};

/// Categories the app itself posts to. They can be renamed but never disappear.
const NEEDED_KEYS: [&str; 5] = ["other_expense", "other_income", "unspecified", "estimated_spending", "bank_fees"];
/// How often spending comes back. Empty for income.
pub const FREQUENCIES: [&str; 2] = ["monthly", "occasional"];
/// What spending is for.
pub const SPENDING_GROUPS: [&str; 4] = ["need", "want", "social", "unclear"];

/// The fields of a category that the user chooses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CategoryDraft {
    /// Name shown on screen.
    pub name: String,
    /// `income` or `expense`. Only used for a new category.
    pub account_type: String,
    /// One of [`FREQUENCIES`]. Ignored for income.
    pub frequency: String,
    /// One of [`SPENDING_GROUPS`]. Ignored for income.
    pub spending_group: String,
}

/// Adds a category or changes one. An empty id adds. (FSD 2.5, `save_ledger_account`)
///
/// Rules: names are unique, because rules in Excel name their category. The type never changes,
/// because it decides on which side of the reports old transactions stand. Returns the id.
///
/// # Errors
/// Refuses a bad or used name, and unknown codes.
pub fn save_category(book: &mut Book, system: &dyn System, id: &str, draft: &CategoryDraft) -> Result<String, AppError> {
    let name = checked_name(&draft.name)?;
    if list_categories(book).iter().any(|other| other.id != id && other.name.eq_ignore_ascii_case(&name)) {
        return Err(AppError::new("category_name_taken"));
    }
    let account_type = if id.is_empty() { draft.account_type.clone() } else { find_category(book, id)?.account_type.clone() };
    let is_expense = account_type == "expense";
    if !matches!(account_type.as_str(), "income" | "expense") || (is_expense && (!FREQUENCIES.contains(&draft.frequency.as_str()) || !SPENDING_GROUPS.contains(&draft.spending_group.as_str()))) {
        return Err(AppError::new("invalid_category"));
    }
    let id = if id.is_empty() { add_category(book, system, &account_type)? } else { id.to_string() };
    let category = category_mut(book, &id)?;
    category.name.clone_from(&name);
    if is_expense {
        category.frequency.clone_from(&draft.frequency);
        if category.spending_group != draft.spending_group {
            category.spending_group.clone_from(&draft.spending_group);
            category.is_reducible = draft.spending_group == "want";
        }
    }
    add_audit_log(book, system, "category_saved", &name);
    Ok(id)
}

/// Shows or hides a category in the lists of choices. (FSD 2.5)
///
/// Rules: transactions and rules that use a hidden category keep it, so hiding never changes a
/// report. Showing a joined category again makes it a separate one, without its old transactions.
///
/// # Errors
/// Refuses to hide a category the app needs, or a name that is in use by now.
pub fn set_category_active(book: &mut Book, system: &dyn System, id: &str, is_active: bool) -> Result<(), AppError> {
    let category = book.ledger_accounts.iter().find(|ledger| ledger.id == id && is_income_or_expense(ledger)).ok_or(AppError::new("category_not_found"))?;
    if !is_active && is_needed(category) {
        return Err(AppError::new("category_needed"));
    }
    if is_active && list_categories(book).iter().any(|other| other.id != id && other.name.eq_ignore_ascii_case(&category.name)) {
        return Err(AppError::new("category_name_taken"));
    }
    let name = category.name.clone();
    for ledger in book.ledger_accounts.iter_mut().filter(|ledger| ledger.id == id) {
        ledger.is_active = is_active;
        ledger.parent_id = None;
    }
    add_audit_log(book, system, if is_active { "category_shown" } else { "category_hidden" }, &name);
    Ok(())
}

/// Moves everything of one category to another and retires the first. (FSD 2.5)
///
/// Rules: corrections, rules, pockets, salaries and saved filters follow. The journal is built
/// again afterwards by the caller.
///
/// # Errors
/// Refuses the same category, two different types, and categories the app needs.
pub fn merge_categories(book: &mut Book, system: &dyn System, id: &str, target_id: &str) -> Result<(), AppError> {
    let (source, target) = (find_category(book, id)?.clone(), find_category(book, target_id)?.clone());
    if source.id == target.id {
        return Err(AppError::new("same_category"));
    }
    if source.account_type != target.account_type {
        return Err(AppError::new("different_category_type"));
    }
    if is_needed(&source) {
        return Err(AppError::new("category_needed"));
    }
    let moved = |current: &mut String| if *current == source.id { current.clone_from(&target.id) };
    book.posting_rules.iter_mut().for_each(|rule| moved(&mut rule.ledger_account_id));
    book.recurring_incomes.iter_mut().for_each(|income| moved(&mut income.ledger_account_id));
    book.journal_lines.iter_mut().for_each(|line| moved(&mut line.ledger_account_id));
    book.posting_overrides.iter_mut().filter_map(|item| item.ledger_account_id.as_mut()).for_each(moved);
    book.bank_account_numbers.iter_mut().filter_map(|number| number.default_ledger_account_id.as_mut()).for_each(moved);
    book.ledger_accounts.iter_mut().filter_map(|ledger| ledger.parent_id.as_mut()).for_each(moved);
    for filter in &mut book.saved_filters {
        filter.criteria = filter.criteria.replace(&source.id, &target.id);
    }
    for ledger in book.ledger_accounts.iter_mut().filter(|ledger| ledger.id == source.id) {
        ledger.is_active = false;
        ledger.parent_id = Some(target.id.clone());
    }
    drop_orphaned_budgets(book);
    add_audit_log(book, system, "categories_merged", &format!("{} > {}", source.name, target.name));
    Ok(())
}

/// Deletes a category of the user that nothing uses. (FSD 2.5)
///
/// # Errors
/// Refuses built-in categories and those in use.
pub fn delete_category(book: &mut Book, system: &dyn System, id: &str) -> Result<(), AppError> {
    let category = find_category(book, id)?;
    if category.is_system {
        return Err(AppError::new("category_needed"));
    }
    if is_used(book, id) {
        return Err(AppError::new("category_in_use"));
    }
    let name = category.name.clone();
    book.ledger_accounts.retain(|ledger| ledger.id != id);
    drop_orphaned_budgets(book);
    add_audit_log(book, system, "category_deleted", &name);
    Ok(())
}

/// Lists the categories that were not joined into another, in the order of their codes.
pub fn list_categories(book: &Book) -> Vec<&LedgerAccount> {
    let mut found: Vec<&LedgerAccount> = book.ledger_accounts.iter().filter(|ledger| ledger.is_category()).collect();
    found.sort_by(|a, b| a.code.cmp(&b.code));
    found
}

/// Tells whether the app cannot work without a category.
pub fn is_needed(category: &LedgerAccount) -> bool {
    NEEDED_KEYS.contains(&category.key.as_str())
}

/// Tells whether any record names a category.
pub fn is_used(book: &Book, id: &str) -> bool {
    book.posting_rules.iter().any(|rule| rule.ledger_account_id == id)
        || book.recurring_incomes.iter().any(|income| income.ledger_account_id == id)
        || book.journal_lines.iter().any(|line| line.ledger_account_id == id)
        || book.posting_overrides.iter().any(|item| item.ledger_account_id.as_deref() == Some(id))
        || book.bank_account_numbers.iter().any(|number| number.default_ledger_account_id.as_deref() == Some(id))
        || book.ledger_accounts.iter().any(|ledger| ledger.parent_id.as_deref() == Some(id))
}

/// Finds a category by its name on screen. The old name of a joined one leads to its successor.
pub fn find_category_by_name(book: &Book, name: &str) -> Option<String> {
    let current = list_categories(book).into_iter().find(|ledger| ledger.name.eq_ignore_ascii_case(name)).map(|ledger| ledger.id.clone());
    current.or_else(|| book.ledger_accounts.iter().find(|ledger| is_income_or_expense(ledger) && ledger.name.eq_ignore_ascii_case(name)).and_then(|ledger| ledger.parent_id.clone()))
}

/// Finds a category that was not joined into another.
///
/// # Errors
/// Fails when there is none.
pub fn find_category<'a>(book: &'a Book, id: &str) -> Result<&'a LedgerAccount, AppError> {
    book.ledger_accounts.iter().find(|ledger| ledger.id == id && ledger.is_category()).ok_or(AppError::new("category_not_found"))
}

/// Adds an empty category next to the catch-all of its type and returns its id.
///
/// Rules: the code continues the catch-all's code, for example `5900-1`, so new categories stand
/// at the end of every list. Each one is its own group in reports.
fn add_category(book: &mut Book, system: &dyn System, account_type: &str) -> Result<String, AppError> {
    let base = book.ledger_by_key(if account_type == "income" { "other_income" } else { "other_expense" }).cloned().ok_or(AppError::new("invalid_category"))?;
    let prefix = format!("{}-", base.code);
    let last_number = book.ledger_accounts.iter().filter_map(|ledger| ledger.code.strip_prefix(&prefix)?.parse::<u32>().ok()).max().unwrap_or(0);
    let id = system.new_id();
    book.ledger_accounts.push(LedgerAccount {
        id: id.clone(),
        code: format!("{prefix}{}", last_number + 1),
        account_type: base.account_type,
        cash_flow_activity: base.cash_flow_activity,
        report_group: id.clone(),
        icon: "tag".to_string(),
        is_active: true,
        ..LedgerAccount::default()
    });
    Ok(id)
}

/// Finds a category for changing.
fn category_mut<'a>(book: &'a mut Book, id: &str) -> Result<&'a mut LedgerAccount, AppError> {
    book.ledger_accounts.iter_mut().find(|ledger| ledger.id == id && ledger.is_category()).ok_or(AppError::new("category_not_found"))
}

/// Tells whether an account stands in the income and expense report.
fn is_income_or_expense(ledger: &LedgerAccount) -> bool {
    matches!(ledger.account_type.as_str(), "income" | "expense")
}
