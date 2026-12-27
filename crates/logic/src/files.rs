//! Features 3.8 to 3.10: void an upload and move it to another account.
//! Also holds the row hash, which every feature that touches rows shares.

use crate::AppError;
use crate::masters::ensure_number;
use crate::ports::System;
use model::{AuditLog, BankAccountNumber, Book, LineResolution, ParsedPocket, StatementFileLine, StatementLine};
use std::collections::{HashMap, HashSet};

/// Computes the hash that is equal for equal rows. (FSD 3.4)
///
/// Why these fields: account, pocket, time, amount and balance almost always identify a row.
/// Description, type and bank id settle the rest. The user's note is left out, because it can
/// be edited in the bank app after the first download.
pub fn build_dedup_key(system: &dyn System, line: &StatementLine) -> String {
    let balance = line.balance_after.map(|money| money.0.to_string()).unwrap_or_default();
    let parts = [
        line.bank_account_id.clone(), line.bank_account_number_id.clone(), line.date.to_string(), line.time.clone(), line.amount.0.to_string(),
        line.description.to_lowercase(), line.line_type.to_lowercase(), balance, line.external_id.clone(),
    ];
    system.sha256(parts.join("|").as_bytes())
}

/// Adds one entry to the change history.
pub fn add_audit_log(book: &mut Book, system: &dyn System, action: &str, detail: &str) {
    book.audit_logs.push(AuditLog { id: system.new_id(), action: action.to_string(), detail: detail.to_string(), created_at: system.now() });
}

/// Finds the hash and twin number of a row by its id.
pub fn find_row_key(book: &Book, line_id: &str) -> Option<(String, u32)> {
    book.statement_lines.iter().find(|line| line.id == line_id).map(|line| (line.dedup_key.clone(), line.occurrence))
}

/// Counts the transactions that would disappear with a file. (FSD 3.9, `preview_void`)
pub fn count_void_lines(book: &Book, file_id: &str) -> usize {
    find_exclusive_lines(book, file_id).len()
}

/// Removes an upload. (FSD 3.9)
///
/// Rules: only rows that no other file holds are deleted. Corrections stay, so uploading the
/// same file again brings them back.
///
/// # Errors
/// Fails when the file was already removed.
pub fn void_statement(book: &mut Book, system: &dyn System, file_id: &str) -> Result<usize, AppError> {
    let file = book.statement_files.iter().find(|file| file.id == file_id).cloned().ok_or(AppError::new("file_not_found"))?;
    let removed = find_exclusive_lines(book, file_id);
    book.statement_lines.retain(|line| !removed.contains(&line.id));
    book.statement_file_lines.retain(|link| link.statement_file_id != file_id);
    book.statement_balances.retain(|balance| balance.statement_file_id != file_id);
    book.statement_files.retain(|other| other.id != file_id);
    add_audit_log(book, system, "statement_voided", &format!("{}|{}", file.file_name, removed.len()));
    Ok(removed.len())
}

/// Moves an upload to another account without a new upload. (FSD 3.10)
///
/// Rules: rows that another file of the old account also holds stay there and are copied.
/// Rows that already exist in the new account are kept once.
///
/// # Errors
/// Fails when the file or account is gone, or the account has another nature.
pub fn reassign_statement(book: &mut Book, system: &dyn System, file_id: &str, target_id: &str) -> Result<(), AppError> {
    let file = book.statement_files.iter().find(|file| file.id == file_id).cloned().ok_or(AppError::new("file_not_found"))?;
    let not_found = AppError::new("account_not_found");
    let source = book.account(&file.bank_account_id).cloned().ok_or(not_found.clone())?;
    let target = book.account(target_id).cloned().ok_or(not_found)?;
    if source.id == target.id {
        return Err(AppError::new("same_account"));
    }
    if source.kind != target.kind {
        return Err(AppError::new("different_account_kind"));
    }
    split_shared_lines(book, system, file_id);
    let line_ids: Vec<String> = book.statement_file_lines.iter().filter(|link| link.statement_file_id == file_id).map(|link| link.statement_line_id.clone()).collect();
    move_lines(book, system, &line_ids, target_id);
    // Balances without any row still have to follow the file.
    let left_behind: HashSet<String> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == source.id).map(|number| number.id.clone()).collect();
    let mut moved_numbers = HashMap::new();
    for index in 0..book.statement_balances.len() {
        let balance = &book.statement_balances[index];
        if balance.statement_file_id == file_id && left_behind.contains(&balance.bank_account_number_id) {
            let number_id = balance.bank_account_number_id.clone();
            book.statement_balances[index].bank_account_number_id = find_target_number(book, system, &mut moved_numbers, &number_id, target_id);
        }
    }
    if let Some(moved) = book.statement_files.iter_mut().find(|other| other.id == file_id) {
        moved.bank_account_id = target_id.to_string();
        moved.detected_by = model::DetectedBy::User;
    }
    remove_unused_numbers(book, &source.id);
    add_audit_log(book, system, "statement_reassigned", &format!("{}|{}", file.file_name, target.name));
    Ok(())
}

/// Moves rows to another account and drops the ones that account already has.
///
/// Rules: the hash holds the account, so it is computed again. A row whose new hash and
/// occurrence already exist is the same transaction: its links move to the existing row.
/// Corrections follow their row.
pub(crate) fn move_lines(book: &mut Book, system: &dyn System, line_ids: &[String], target_id: &str) {
    let moving: HashSet<&String> = line_ids.iter().collect();
    let mut stored: HashMap<(String, u32), String> = book.statement_lines.iter()
        .filter(|line| line.bank_account_id == target_id && !moving.contains(&line.id))
        .map(|line| ((line.dedup_key.clone(), line.occurrence), line.id.clone())).collect();
    let mut number_ids: HashMap<String, String> = HashMap::new();
    let mut replaced_by: HashMap<String, String> = HashMap::new();
    let mut old_to_new_keys: HashMap<(String, u32), String> = HashMap::new();
    for index in 0..book.statement_lines.len() {
        if !moving.contains(&book.statement_lines[index].id) {
            continue;
        }
        let old_number_id = book.statement_lines[index].bank_account_number_id.clone();
        let number_id = find_target_number(book, system, &mut number_ids, &old_number_id, target_id);
        let line = &mut book.statement_lines[index];
        line.bank_account_id = target_id.to_string();
        line.bank_account_number_id = number_id;
        let new_key = build_dedup_key(system, line);
        let old_key = std::mem::replace(&mut line.dedup_key, new_key.clone());
        old_to_new_keys.insert((old_key, line.occurrence), new_key.clone());
        let line_id = line.id.clone();
        if let Some(existing) = stored.insert((new_key.clone(), line.occurrence), line_id.clone()) {
            stored.insert((new_key, line.occurrence), existing.clone());
            replaced_by.insert(line_id, existing);
        }
    }
    book.statement_lines.retain(|line| !replaced_by.contains_key(&line.id));
    for link in &mut book.statement_file_lines {
        if let Some(existing) = replaced_by.get(&link.statement_line_id) {
            link.statement_line_id.clone_from(existing);
            link.resolution = LineResolution::Existing;
        }
    }
    for balance in &mut book.statement_balances {
        if let Some(number_id) = number_ids.get(&balance.bank_account_number_id) {
            balance.bank_account_number_id.clone_from(number_id);
        }
    }
    for correction in &mut book.posting_overrides {
        if let Some(new_key) = old_to_new_keys.get(&(correction.dedup_key.clone(), correction.occurrence)) {
            correction.dedup_key.clone_from(new_key);
        }
    }
}

/// Finds the pocket in the target account that equals a pocket elsewhere, or creates it.
fn find_target_number(book: &mut Book, system: &dyn System, known: &mut HashMap<String, String>, number_id: &str, target_id: &str) -> String {
    if let Some(found) = known.get(number_id) {
        return found.clone();
    }
    let old: Option<BankAccountNumber> = book.bank_account_numbers.iter().find(|number| number.id == number_id).cloned();
    let Some(old) = old else { return number_id.to_string() };
    let pocket = ParsedPocket { number: (!old.number.is_empty()).then(|| old.number.clone()), label: old.label.clone(), opening_balance: None, closing_balance: None };
    let is_new = !book.bank_account_numbers.iter().any(|number| number.bank_account_id == target_id && number.number == old.number && number.label == old.label);
    let new_id = ensure_number(book, system, target_id, &pocket);
    if is_new && let Some(created) = book.bank_account_numbers.iter_mut().find(|number| number.id == new_id) {
        created.default_ledger_account_id = created.default_ledger_account_id.take().or(old.default_ledger_account_id);
        created.is_emergency_fund |= old.is_emergency_fund;
    }
    known.insert(number_id.to_string(), new_id.clone());
    new_id
}

/// Lists the rows that only this file holds.
fn find_exclusive_lines(book: &Book, file_id: &str) -> HashSet<String> {
    let shared: HashSet<&String> = book.statement_file_lines.iter().filter(|link| link.statement_file_id != file_id).map(|link| &link.statement_line_id).collect();
    book.statement_file_lines.iter()
        .filter(|link| link.statement_file_id == file_id && !shared.contains(&link.statement_line_id))
        .map(|link| link.statement_line_id.clone()).collect()
}

/// Gives a file its own copy of every row it shares with other files.
fn split_shared_lines(book: &mut Book, system: &dyn System, file_id: &str) {
    let own = find_exclusive_lines(book, file_id);
    let mut copies: Vec<StatementLine> = Vec::new();
    for index in 0..book.statement_file_lines.len() {
        let link: &StatementFileLine = &book.statement_file_lines[index];
        if link.statement_file_id != file_id || own.contains(&link.statement_line_id) {
            continue;
        }
        let Some(line) = book.statement_lines.iter().find(|line| line.id == link.statement_line_id) else { continue };
        let copy = StatementLine { id: system.new_id(), ..line.clone() };
        let link = &mut book.statement_file_lines[index];
        link.statement_line_id.clone_from(&copy.id);
        link.resolution = LineResolution::New;
        copies.push(copy);
    }
    book.statement_lines.extend(copies);
}

/// Deletes pockets that no row and no balance uses any more.
///
/// Why: a leftover number would make the next file match two accounts.
fn remove_unused_numbers(book: &mut Book, account_id: &str) {
    let used: HashSet<String> = book.statement_lines.iter().map(|line| line.bank_account_number_id.clone())
        .chain(book.statement_balances.iter().map(|balance| balance.bank_account_number_id.clone())).collect();
    book.bank_account_numbers.retain(|number| number.bank_account_id != account_id || used.contains(&number.id));
}
