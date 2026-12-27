//! Module 6, the review box: transactions that need an answer from the user.

use crate::AppError;
use crate::corrections::{Correction, save_overrides};
use crate::files::add_audit_log;
use crate::masters::create_own_account;
use crate::ports::System;
use crate::transactions::{Transaction, TransactionKind};
use model::{BankAccountNumber, Book, Date, Money};
use std::collections::{BTreeMap, HashSet};

/// Shortest digit run that can be an account number.
const MIN_NUMBER_LENGTH: usize = 6;

/// Similar transactions with the same question. (FSD 6.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewGroup {
    /// Description without numbers, or the text key of a computed entry.
    pub title: String,
    /// The question.
    pub reason: String,
    /// `in` or `out`.
    pub direction: &'static str,
    /// Sum of all amounts, without sign.
    pub total_amount: Money,
    /// First day.
    pub first_date: Date,
    /// Last day.
    pub last_date: Date,
    /// Category that applies until the user decides.
    pub category_id: String,
    /// Kind of the first transaction.
    pub kind: TransactionKind,
    /// Account number found in the text, or empty.
    pub number: String,
    /// The transactions.
    pub keys: Vec<(String, u32)>,
}

/// Transfers to one own account whose statement is missing. (FSD 6.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrackedAccount {
    /// The account.
    pub account_id: String,
    /// Money sent there minus money that came back.
    pub amount: Money,
    /// First day.
    pub first_date: Date,
    /// Last day.
    pub last_date: Date,
    /// The transfers.
    pub keys: Vec<(String, u32)>,
}

/// Groups everything that needs a look, largest amount first. (FSD 6.1)
pub fn list_review_groups(transactions: &[Transaction]) -> Vec<ReviewGroup> {
    let mut groups: BTreeMap<(String, &str, bool), ReviewGroup> = BTreeMap::new();
    for row in transactions.iter().filter(|row| !row.review_reason.is_empty()) {
        let title = group_title(&row.description);
        let is_incoming = row.amount > Money::ZERO && matches!(row.kind, TransactionKind::Income | TransactionKind::Expense);
        let group = groups.entry((title.to_lowercase(), row.review_reason.as_str(), is_incoming)).or_insert_with(|| ReviewGroup {
            title,
            reason: row.review_reason.clone(),
            direction: if is_incoming { "in" } else { "out" },
            total_amount: Money::ZERO,
            first_date: row.date,
            last_date: row.date,
            category_id: row.category_id.clone(),
            kind: row.kind,
            number: find_number(&row.description),
            keys: Vec::new(),
        });
        group.total_amount += row.amount.abs();
        group.first_date = group.first_date.min(row.date);
        group.last_date = group.last_date.max(row.date);
        group.keys.push((row.key.clone(), row.occurrence));
    }
    let mut groups: Vec<ReviewGroup> = groups.into_values().collect();
    groups.sort_by_key(|group| -group.total_amount);
    groups
}

/// Lists own accounts without a statement that money went to, largest first. (FSD 6.1)
///
/// Rules: transfers the user already answered are left out, so the same question never returns.
pub fn list_untracked_accounts(book: &Book, transactions: &[Transaction]) -> Vec<UntrackedAccount> {
    let untracked_id = book.ledger_by_key(crate::posting::UNTRACKED_KEY).map(|ledger| ledger.id.as_str()).unwrap_or_default();
    let mut accounts: BTreeMap<&str, UntrackedAccount> = BTreeMap::new();
    for row in transactions.iter().filter(|row| row.kind == TransactionKind::Untracked && row.review_reason.is_empty() && !row.is_corrected) {
        let Some(place) = &row.other_place else { continue };
        let account = accounts.entry(&place.account_id).or_insert_with(|| UntrackedAccount { account_id: place.account_id.clone(), amount: Money::ZERO, first_date: row.date, last_date: row.date, keys: Vec::new() });
        account.first_date = account.first_date.min(row.date);
        account.last_date = account.last_date.max(row.date);
        account.keys.push((row.key.clone(), row.occurrence));
    }
    let corrected: HashSet<(&str, u32)> = book.posting_overrides.iter().map(|item| (item.dedup_key.as_str(), item.occurrence)).collect();
    let answered_lines: HashSet<&str> = book.statement_lines.iter().filter(|line| corrected.contains(&(line.dedup_key.as_str(), line.occurrence))).map(|line| line.id.as_str()).collect();
    let answered: HashSet<&str> = book.journal_entry_sources.iter().filter(|source| answered_lines.contains(source.statement_line_id.as_str())).map(|source| source.journal_entry_id.as_str()).collect();
    for line in book.journal_lines.iter().filter(|line| line.ledger_account_id == untracked_id && !answered.contains(line.journal_entry_id.as_str())) {
        if let Some(account) = line.bank_account_id.as_ref().and_then(|id| accounts.get_mut(id.as_str())) {
            account.amount += line.change();
        }
    }
    let mut accounts: Vec<UntrackedAccount> = accounts.into_values().filter(|account| account.amount != Money::ZERO).collect();
    accounts.sort_by_key(|account| -account.amount.abs());
    accounts
}

/// Turns all transfers to an account into spending of one category. (FSD 6.2, `classify_untracked`)
///
/// For accounts whose statement will never come. Money that came back lowers the spending.
/// Should the statement turn up after all, the transfers are paired again and this choice rests.
///
/// # Errors
/// Refuses an unknown category or an account without open transfers.
pub fn classify_untracked(book: &mut Book, system: &dyn System, transactions: &[Transaction], account_id: &str, category_id: &str) -> Result<(), AppError> {
    let account = list_untracked_accounts(book, transactions).into_iter().find(|account| account.account_id == account_id).ok_or(AppError::new("account_not_found"))?;
    save_overrides(book, system, &account.keys, &Correction { category_id: Some(category_id.to_string()), ..Correction::default() })?;
    for item in book.posting_overrides.iter_mut().filter(|item| account.keys.contains(&(item.dedup_key.clone(), item.occurrence))) {
        item.is_provisional = true;
    }
    Ok(())
}

/// Registers a number as an own account. (FSD 6.2, `register_own_account`)
///
/// Rules: the number joins a chosen account, or creates a new one for an owner and a bank. A
/// number that is known already is only confirmed, so nothing is recorded twice.
///
/// # Errors
/// Refuses a number that is too short, already known, or without an owner and bank.
pub fn register_own_account(book: &mut Book, system: &dyn System, number: &str, account_id: &str, member_id: &str, bank_name: &str) -> Result<(), AppError> {
    let number: String = number.chars().filter(char::is_ascii_digit).collect();
    if number.len() < MIN_NUMBER_LENGTH {
        return Err(AppError::new("number_too_short"));
    }
    if let Some(known) = book.bank_account_numbers.iter_mut().find(|item| item.number == number) {
        if known.is_registered || (!account_id.is_empty() && known.bank_account_id != account_id) {
            return Err(AppError::new("number_known"));
        }
        known.is_registered = true;
        add_audit_log(book, system, "own_account_registered", "");
        return Ok(());
    }
    if !account_id.is_empty() {
        let account = book.account(account_id).ok_or(AppError::new("account_not_found"))?;
        let label = account.name.clone();
        book.bank_account_numbers.push(BankAccountNumber { id: system.new_id(), bank_account_id: account_id.to_string(), number, label, default_ledger_account_id: None, is_emergency_fund: false, is_registered: true, is_active: true });
    } else {
        if book.member(member_id).is_none() {
            return Err(AppError::new("member_not_found"));
        }
        if bank_name.trim().is_empty() {
            return Err(AppError::new("invalid_name"));
        }
        create_own_account(book, system, member_id, bank_name.trim(), &number);
        if let Some(item) = book.bank_account_numbers.iter_mut().find(|item| item.number == number) {
            item.is_registered = true;
        }
    }
    add_audit_log(book, system, "own_account_registered", "");
    Ok(())
}

/// Shortens a description to the part similar transactions share.
///
/// Rules: everything from the first word with a digit on is dropped. When nothing would be left,
/// the whole description stays.
pub fn group_title(description: &str) -> String {
    let words: Vec<&str> = description.split_whitespace().take_while(|word| !word.chars().any(|letter| letter.is_ascii_digit())).collect();
    if words.is_empty() || description.starts_with("calculated.") { description.to_string() } else { words.join(" ") }
}

/// Finds the first digit run that is long enough to be an account number.
fn find_number(description: &str) -> String {
    description.split(|letter: char| !letter.is_ascii_digit()).find(|run| run.len() >= MIN_NUMBER_LENGTH).unwrap_or_default().to_string()
}
