//! Feature 3.3: find out which account a statement belongs to.

use crate::masters::{find_members_by_name, find_source_bank, is_owner_part, is_same_bank_type};
use model::{BankAccount, Book, DetectedBy, ParsedStatement, ReaderKind};

/// Result of looking for the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detection {
    /// Exactly one account fits.
    Found(String, DetectedBy),
    /// Several accounts fit, so the user has to choose.
    Ambiguous(Vec<String>),
    /// Nothing fits, so a new account is needed.
    New,
}

/// Finds the account of a statement. (FSD 3.3)
///
/// Rules, strongest proof first:
/// 1. A number in the file that is already known.
/// 2. The printed owner name, when the file has no number, or when the bank keeps many
///    pockets in one account and this is simply a pocket nobody has seen yet.
/// 3. A file name keyword of the user, unless the content contradicts it.
/// 4. Otherwise the account is new.
pub fn detect_account(book: &Book, statement: &ParsedStatement, file_name: &str) -> Detection {
    let by_number = match_by_number(book, statement);
    if !by_number.is_empty() {
        return settle(by_number, DetectedBy::Number);
    }
    let has_number = statement.pockets.iter().any(|pocket| pocket.number.is_some());
    if !has_number || has_many_pockets(statement.reader) {
        let by_name = match_by_printed_name(book, statement);
        if !by_name.is_empty() {
            return settle(by_name, DetectedBy::PrintedName);
        }
    }
    let by_keyword = match_by_file_name(book, statement, file_name, has_number);
    if by_keyword.is_empty() { Detection::New } else { settle(by_keyword, DetectedBy::Keyword) }
}

/// Lists the accounts a user may pick for a statement: same bank and same nature.
pub fn list_possible_accounts(book: &Book, reader: ReaderKind, template_id: Option<&str>) -> Vec<String> {
    book.bank_accounts.iter().filter(|account| is_same_bank(book, account, reader, template_id)).map(|account| account.id.clone()).collect()
}

/// Turns a list of candidates into one answer or a question.
fn settle(mut candidates: Vec<String>, by: DetectedBy) -> Detection {
    candidates.dedup();
    if candidates.len() == 1 { Detection::Found(candidates.remove(0), by) } else { Detection::Ambiguous(candidates) }
}

/// Finds accounts that already hold one of the printed numbers.
fn match_by_number(book: &Book, statement: &ParsedStatement) -> Vec<String> {
    let printed: Vec<&str> = statement.pockets.iter().filter_map(|pocket| pocket.number.as_deref()).collect();
    book.bank_accounts.iter()
        .filter(|account| is_same_bank(book, account, statement.reader, statement.template_id.as_deref()))
        .filter(|account| book.bank_account_numbers.iter().any(|number| number.bank_account_id == account.id && printed.contains(&number.number.as_str())))
        .map(|account| account.id.clone())
        .collect()
}

/// Finds accounts of the same bank whose owner has the printed name.
///
/// The Excel template can hold any bank, so there the account name must fit as well,
/// and a missing owner on either side does not count against it.
fn match_by_printed_name(book: &Book, statement: &ParsedStatement) -> Vec<String> {
    let members = find_members_by_name(book, &statement.owner_name);
    let is_owner = |account: &BankAccount| account.member_id.as_ref().is_some_and(|id| members.contains(id));
    let is_template = statement.reader == ReaderKind::ExcelTemplate;
    let label = statement.pockets.first().map(|pocket| pocket.label.to_lowercase()).unwrap_or_default();
    book.bank_accounts.iter()
        .filter(|account| is_same_bank(book, account, statement.reader, statement.template_id.as_deref()))
        .filter(|account| {
            if !is_template {
                return is_owner(account);
            }
            // "BCA Dinda" may mean the account "BCA" that a transfer revealed, "BCA Bisnis" is another one.
            let is_owner_of = |rest: &str| is_owner_part(book, account.member_id.as_ref(), &statement.owner_name, rest);
            let starts_with = |name: &str| label.strip_prefix(&name.to_lowercase()).is_some_and(|rest| rest.is_empty() || (rest.starts_with(' ') && is_owner_of(rest)));
            let is_named = starts_with(&account.name) || book.bank_account_numbers.iter().any(|number| number.bank_account_id == account.id && starts_with(&number.label));
            is_named && (is_owner(account) || account.member_id.is_none() || statement.owner_name.is_empty())
        })
        .map(|account| account.id.clone())
        .collect()
}

/// Finds accounts whose user keyword appears in the file name.
///
/// Rules: an account that already has a number is skipped when the file prints a different one,
/// because the content always beats the file name.
fn match_by_file_name(book: &Book, statement: &ParsedStatement, file_name: &str, has_number: bool) -> Vec<String> {
    let file_name = file_name.to_lowercase();
    book.bank_accounts.iter()
        .filter(|account| is_same_bank(book, account, statement.reader, statement.template_id.as_deref()))
        .filter(|account| !has_number || !book.bank_account_numbers.iter().any(|number| number.bank_account_id == account.id && !number.number.is_empty()))
        .filter(|account| book.bank_account_keywords.iter().any(|item| item.bank_account_id == account.id && file_name.contains(&item.keyword.to_lowercase())))
        .map(|account| account.id.clone())
        .collect()
}

/// Tells whether an account can be the source of a statement layout.
///
/// The Excel template fits every account whose bank has no reader of its own.
fn is_same_bank(book: &Book, account: &BankAccount, reader: ReaderKind, template_id: Option<&str>) -> bool {
    if reader == ReaderKind::ExcelTemplate {
        return book.bank(&account.bank_id).is_some_and(|bank| matches!(bank.reader, ReaderKind::ExcelTemplate | ReaderKind::Template));
    }
    if reader == ReaderKind::Template {
        return find_source_bank(book, reader, template_id).is_some_and(|bank| is_same_bank_type(book, account, &bank.id));
    }
    book.banks.iter().any(|bank| bank.reader == reader && is_same_bank_type(book, account, &bank.id))
}

/// Tells whether one account of this bank holds many numbered pockets.
fn has_many_pockets(reader: ReaderKind) -> bool {
    matches!(reader, ReaderKind::JagoPocket | ReaderKind::JagoMonthly)
}
