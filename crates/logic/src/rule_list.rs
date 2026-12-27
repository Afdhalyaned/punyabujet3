//! Feature 2.5, second half: the list of category rules.
//!
//! Rules of the user are tried before the built-in ones, in the order the user gives them.

use crate::AppError;
use crate::categories::{FREQUENCIES, find_category};
use crate::corrections::MIN_KEYWORD_LENGTH;
use crate::files::add_audit_log;
use crate::ports::{Defaults, System};
use model::{Book, PostingRule};
use std::collections::{HashMap, HashSet};

/// Distance between the priorities of two rules, so one can be placed in between later.
pub(crate) const PRIORITY_STEP: u32 = 10;
/// Ways to compare a keyword.
pub const MATCH_TYPES: [&str; 3] = ["prefix", "word", "contains"];

/// Adds a rule of the user or changes any rule. An empty id adds. (FSD 2.5, `save_posting_rule`)
///
/// Rules: `draft` carries conditions and result. Its id, order, origin and switch are ignored. A
/// new rule is tried first, because it is the user's latest word. The app's own rules for moving
/// money between accounts can only be switched off.
///
/// # Errors
/// Refuses short keywords, a rule that would fit everything, unknown links, and conditions
/// another rule of the user already has.
pub fn save_rule(book: &mut Book, system: &dyn System, id: &str, draft: &PostingRule) -> Result<(), AppError> {
    let old = if id.is_empty() { None } else { Some(find_rule(book, id)?.clone()) };
    if old.as_ref().is_some_and(|rule| find_category(book, &rule.ledger_account_id).is_err()) {
        return Err(AppError::new("rule_is_fixed"));
    }
    let mut rule = PostingRule { keyword: draft.keyword.trim().to_string(), note_keyword: draft.note_keyword.trim().to_string(), line_type: draft.line_type.trim().to_string(), ..draft.clone() };
    check_rule(book, &rule)?;
    let origin = old.as_ref().map_or("user", |rule| rule.origin.as_str()).to_string();
    if origin == "user" && book.posting_rules.iter().any(|other| other.origin == "user" && other.id != id && has_same_conditions(other, &rule)) {
        return Err(AppError::new("rule_exists"));
    }
    if let Some(old) = old {
        rule = PostingRule { id: old.id, priority: old.priority, origin, is_active: old.is_active, ..rule };
        let text = rule.keyword.clone();
        book.posting_rules.iter_mut().filter(|other| other.id == rule.id).for_each(|other| other.clone_from(&rule));
        add_audit_log(book, system, "rule_changed", &text);
    } else {
        add_first_rule(book, system, rule);
    }
    Ok(())
}

/// Puts a new rule of the user in front of all others.
pub(crate) fn add_first_rule(book: &mut Book, system: &dyn System, rule: PostingRule) {
    let text = rule.keyword.clone();
    book.posting_rules.push(PostingRule { id: system.new_id(), priority: 0, origin: "user".to_string(), is_active: true, ..rule });
    renumber_rules(book);
    add_audit_log(book, system, "rule_created", &text);
}

/// Switches a rule on or off. (FSD 2.5)
///
/// # Errors
/// Fails when the rule is gone.
pub fn set_rule_active(book: &mut Book, system: &dyn System, id: &str, is_active: bool) -> Result<(), AppError> {
    let text = rule_text(find_rule(book, id)?);
    book.posting_rules.iter_mut().filter(|rule| rule.id == id).for_each(|rule| rule.is_active = is_active);
    add_audit_log(book, system, if is_active { "rule_switched_on" } else { "rule_switched_off" }, &text);
    Ok(())
}

/// Moves a rule of the user one place up or down. At the end of the list nothing happens. (FSD 2.5)
///
/// # Errors
/// Fails when the rule is gone or built in.
pub fn move_rule(book: &mut Book, system: &dyn System, id: &str, is_up: bool) -> Result<(), AppError> {
    let text = rule_text(find_rule(book, id)?);
    renumber_rules(book);
    let order: Vec<(String, u32)> = list_user_rules(book).iter().map(|rule| (rule.id.clone(), rule.priority)).collect();
    let position = order.iter().position(|(other, _)| other == id).ok_or(AppError::new("rule_is_fixed"))?;
    let other = if is_up { position.checked_sub(1) } else { Some(position + 1).filter(|next| *next < order.len()) };
    if let Some(other) = other {
        let swapped = HashMap::from([(order[position].0.as_str(), order[other].1), (order[other].0.as_str(), order[position].1)]);
        for rule in &mut book.posting_rules {
            rule.priority = swapped.get(rule.id.as_str()).copied().unwrap_or(rule.priority);
        }
        add_audit_log(book, system, "rule_moved", &text);
    }
    Ok(())
}

/// Deletes a rule of the user. Built-in rules can only be switched off. (FSD 2.5)
///
/// # Errors
/// Refuses built-in rules.
pub fn delete_rule(book: &mut Book, system: &dyn System, id: &str) -> Result<(), AppError> {
    let rule = find_rule(book, id)?;
    if rule.origin != "user" {
        return Err(AppError::new("rule_is_fixed"));
    }
    let text = rule_text(rule);
    book.posting_rules.retain(|rule| rule.id != id);
    add_audit_log(book, system, "rule_deleted", &text);
    Ok(())
}

/// Brings all built-in rules back to how the app came. Rules of the user stay. (FSD 2.5, `reset_default_rules`)
pub fn reset_default_rules(book: &mut Book, system: &dyn System, defaults: &dyn Defaults) {
    let rules = build_default_rules(book, defaults);
    book.posting_rules.retain(|rule| rule.origin == "user");
    book.posting_rules.extend(rules);
    add_audit_log(book, system, "default_rules_reset", "");
}

/// Lists the ids of built-in rules that differ from how the app came.
pub fn list_changed_default_rules(book: &Book, defaults: &dyn Defaults) -> HashSet<String> {
    let mark = |rule: &PostingRule| PostingRule { id: String::new(), priority: 0, ..rule.clone() };
    let originals = build_default_rules(book, defaults);
    book.posting_rules.iter().filter(|rule| rule.origin != "user").filter(|rule| {
        let marked = mark(rule);
        !originals.iter().any(|other| other.priority == rule.priority && mark(other) == marked)
    }).map(|rule| rule.id.clone()).collect()
}

/// Lists the rules of the user in the order they are tried.
pub fn list_user_rules(book: &Book) -> Vec<&PostingRule> {
    list_rules(book, true)
}

/// Lists the built-in rules in the order they are tried.
pub fn list_default_rules(book: &Book) -> Vec<&PostingRule> {
    list_rules(book, false)
}

/// Lists one half of the rules by priority.
fn list_rules(book: &Book, is_user: bool) -> Vec<&PostingRule> {
    let mut rules: Vec<&PostingRule> = book.posting_rules.iter().filter(|rule| (rule.origin == "user") == is_user).collect();
    rules.sort_by_key(|rule| rule.priority);
    rules
}

/// Builds the built-in rules with the banks and categories of this book.
///
/// Rules: a category that was joined into another one leads to the other.
fn build_default_rules(book: &Book, defaults: &dyn Defaults) -> Vec<PostingRule> {
    let source = defaults.starting_book();
    let banks: HashMap<&str, &str> = source.banks.iter().filter_map(|bank| Some((bank.id.as_str(), book.banks.iter().find(|own| own.reader == bank.reader)?.id.as_str()))).collect();
    let categories: HashMap<&str, &str> = source.ledger_accounts.iter().filter_map(|ledger| {
        let own = book.ledger_by_key(&ledger.key)?;
        Some((ledger.id.as_str(), own.parent_id.as_ref().unwrap_or(&own.id).as_str()))
    }).collect();
    source.posting_rules.iter().filter_map(|rule| {
        let bank_id = match &rule.bank_id {
            Some(id) => Some(banks.get(id.as_str())?.to_string()),
            None => None,
        };
        Some(PostingRule { bank_id, ledger_account_id: categories.get(rule.ledger_account_id.as_str())?.to_string(), ..rule.clone() })
    }).collect()
}

/// Checks the conditions and the result of a rule.
fn check_rule(book: &Book, rule: &PostingRule) -> Result<(), AppError> {
    let is_short = |text: &str| !text.is_empty() && text.chars().count() < MIN_KEYWORD_LENGTH;
    if is_short(&rule.keyword) || is_short(&rule.note_keyword) {
        return Err(AppError::new("keyword_too_short"));
    }
    if rule.keyword.is_empty() && rule.note_keyword.is_empty() && rule.line_type.is_empty() && rule.amount.is_none() {
        return Err(AppError::new("rule_without_condition"));
    }
    let has_links = rule.bank_id.as_ref().is_none_or(|id| book.bank(id).is_some())
        && rule.bank_account_number_id.as_ref().is_none_or(|id| book.bank_account_numbers.iter().any(|number| number.id == *id));
    let has_codes = MATCH_TYPES.contains(&rule.match_type.as_str()) && matches!(rule.direction.as_str(), "" | "in" | "out") && (rule.frequency.is_empty() || FREQUENCIES.contains(&rule.frequency.as_str()));
    if !has_links || !has_codes {
        return Err(AppError::new("invalid_rule"));
    }
    find_category(book, &rule.ledger_account_id).map(|_| ())
}

/// Tells whether two rules look for exactly the same.
fn has_same_conditions(one: &PostingRule, other: &PostingRule) -> bool {
    let conditions = |rule: &PostingRule| (rule.keyword.to_lowercase(), rule.note_keyword.to_lowercase(), rule.line_type.to_lowercase(), rule.direction.clone(), rule.amount, rule.bank_id.clone(), rule.bank_account_number_id.clone());
    conditions(one) == conditions(other)
}

/// Gives the rules of the user evenly spaced priorities without changing their order.
fn renumber_rules(book: &mut Book) {
    let mut rules: Vec<&mut PostingRule> = book.posting_rules.iter_mut().filter(|rule| rule.origin == "user").collect();
    rules.sort_by_key(|rule| rule.priority);
    for (index, rule) in rules.into_iter().enumerate() {
        rule.priority = (index as u32 + 1) * PRIORITY_STEP;
    }
}

/// Finds a rule.
fn find_rule<'a>(book: &'a Book, id: &str) -> Result<&'a PostingRule, AppError> {
    book.posting_rules.iter().find(|rule| rule.id == id).ok_or(AppError::new("rule_not_found"))
}

/// The most telling condition of a rule, for the change history.
fn rule_text(rule: &PostingRule) -> String {
    [&rule.keyword, &rule.note_keyword, &rule.line_type].into_iter().find(|text| !text.is_empty()).cloned().unwrap_or_default()
}
