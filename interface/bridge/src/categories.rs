//! Builds the page of categories and rules, and reads what its dialogs send. (FSD 2.5)

use crate::transactions::{owner_name, read_amount};
use logic::AppError;
use logic::categories::{CategoryDraft, FREQUENCIES, SPENDING_GROUPS, is_needed, is_used, list_categories};
use logic::masters::last_digits;
use logic::ports::Defaults;
use logic::posting::rules::find_matching_lines;
use logic::rule_list::{MATCH_TYPES, list_changed_default_rules, list_default_rules, list_user_rules};
use logic::transactions::list_transactions;
use model::{Book, Money, PostingRule};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Transactions shown as examples while a rule is written.
const SAMPLE_COUNT: usize = 3;

/// Categories with their use, all rules, and the choices for the dialogs.
pub fn category_page(book: &Book, defaults: &dyn Defaults) -> Value {
    let mut use_by_category: HashMap<String, (usize, Money)> = HashMap::new();
    for row in list_transactions(book).into_iter().filter(|row| !row.category_id.is_empty()) {
        let entry = use_by_category.entry(row.category_id).or_default();
        *entry = (entry.0 + 1, entry.1 + row.amount);
    }
    let categories: Vec<Value> = list_categories(book).into_iter().map(|category| {
        let (count, total) = use_by_category.get(&category.id).copied().unwrap_or_default();
        json!({
            "id": category.id, "name": category.name, "type": category.account_type, "frequency": category.frequency, "spending_group": category.spending_group, "is_active": category.is_active,
            "is_needed": is_needed(category), "can_delete": !category.is_system && !is_used(book, &category.id), "transaction_count": count, "total": total.abs().0,
        })
    }).collect();
    let merged: Vec<Value> = book.ledger_accounts.iter().filter(|ledger| matches!(ledger.account_type.as_str(), "income" | "expense")).filter_map(|ledger| {
        let target = book.ledger_accounts.iter().find(|other| Some(&other.id) == ledger.parent_id.as_ref())?;
        Some(json!({ "id": ledger.id, "name": ledger.name, "target_name": target.name }))
    }).collect();
    let mut hits: HashMap<&str, usize> = HashMap::new();
    for id in book.journal_entries.iter().filter_map(|entry| entry.posting_rule_id.as_deref()) {
        *hits.entry(id).or_default() += 1;
    }
    let changed = list_changed_default_rules(book, defaults);
    let show = |rule: &PostingRule| {
        let ledger = book.ledger_accounts.iter().find(|ledger| ledger.id == rule.ledger_account_id);
        json!({
            "id": rule.id, "keyword": rule.keyword, "note_keyword": rule.note_keyword, "line_type": rule.line_type, "match_type": rule.match_type, "direction": rule.direction,
            "amount": rule.amount.map(|amount| amount.0), "bank_id": rule.bank_id, "bank_name": rule.bank_id.as_ref().and_then(|id| book.bank(id)).map(|bank| bank.name.as_str()),
            "number_id": rule.bank_account_number_id, "category_id": rule.ledger_account_id, "category_name": ledger.map(|ledger| ledger.name.as_str()), "frequency": rule.frequency,
            "is_review_required": rule.is_review_required, "is_active": rule.is_active, "is_user": rule.origin == "user", "is_changed": changed.contains(&rule.id),
            // Rules that only say "this money moved" have no category to choose.
            "is_fixed": !ledger.is_some_and(|ledger| ledger.is_category()), "hit_count": hits.get(rule.id.as_str()).copied().unwrap_or(0),
        })
    };
    json!({
        "categories": categories, "merged": merged, "user_rules": list_user_rules(book).into_iter().map(show).collect::<Vec<_>>(), "default_rules": list_default_rules(book).into_iter().map(show).collect::<Vec<_>>(),
        "frequencies": FREQUENCIES, "spending_groups": SPENDING_GROUPS, "match_types": MATCH_TYPES, "banks": banks(book), "pockets": pockets(book), "is_empty_profile": book.statement_lines.is_empty(),
    })
}

/// How many stored rows a rule under construction would fit, with a few of the newest.
///
/// # Errors
/// Refuses an amount that cannot be read.
pub fn rule_test(book: &Book, arguments: &Value) -> Result<Value, AppError> {
    let rule = read_posting_rule(arguments)?;
    if rule.keyword.trim().is_empty() && rule.note_keyword.trim().is_empty() && rule.line_type.trim().is_empty() && rule.amount.is_none() {
        return Ok(json!({ "count": 0, "samples": [] }));
    }
    let mut lines = find_matching_lines(book, &rule);
    lines.sort_by_key(|line| std::cmp::Reverse(line.date));
    let samples: Vec<Value> = lines.iter().take(SAMPLE_COUNT).map(|line| json!({ "date": line.date.to_string(), "description": line.description, "amount": line.amount.0 })).collect();
    Ok(json!({ "count": lines.len(), "samples": samples }))
}

/// Reads the dialog of a rule.
///
/// # Errors
/// Refuses an amount that cannot be read, instead of quietly saving a rule without it.
pub fn read_posting_rule(arguments: &Value) -> Result<PostingRule, AppError> {
    let read = |key: &str| arguments[key].as_str().unwrap_or_default().trim().to_string();
    let link = |key: &str| Some(read(key)).filter(|id| !id.is_empty());
    let amount = match read("amount") {
        text if text.is_empty() => None,
        text => Some(read_amount(&text).filter(|amount| *amount != Money::ZERO).ok_or(AppError::new("unreadable_amount"))?),
    };
    Ok(PostingRule {
        bank_id: link("bank_id"), bank_account_number_id: link("number_id"), line_type: read("line_type"), keyword: read("keyword"), match_type: read("match_type"), note_keyword: read("note_keyword"),
        direction: read("direction"), amount, ledger_account_id: read("category_id"), frequency: read("frequency"), is_review_required: arguments["is_review_required"].as_bool().unwrap_or(false), ..PostingRule::default()
    })
}

/// Reads the dialog of a category.
pub fn read_category(arguments: &Value) -> CategoryDraft {
    let read = |key: &str| arguments[key].as_str().unwrap_or_default().to_string();
    CategoryDraft { name: read("name"), account_type: read("type"), frequency: read("frequency"), spending_group: read("spending_group") }
}

/// The category of every transaction, to count what a change moved.
pub fn categories_by_transaction(book: &Book) -> HashMap<(String, u32), String> {
    list_transactions(book).into_iter().map(|row| ((row.key, row.occurrence), row.category_id)).collect()
}

/// Statement types as choices, one per bank and kind.
fn banks(book: &Book) -> Vec<Value> {
    book.banks.iter().filter(|bank| bank.is_active).map(|bank| json!({ "id": bank.id, "name": bank.name, "statement_type": bank.statement_type })).collect()
}

/// Account numbers and pockets as choices.
fn pockets(book: &Book) -> Vec<Value> {
    book.bank_account_numbers.iter().filter_map(|number| {
        let account = book.account(&number.bank_account_id).filter(|account| account.is_active)?;
        Some(json!({ "id": number.id, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "label": number.label, "masked_number": last_digits(&number.number) }))
    }).collect()
}
