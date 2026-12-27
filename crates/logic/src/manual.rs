//! Module 9: what no statement tells, typed in by the user.

use crate::AppError;
use crate::categories::find_category;
use crate::files::add_audit_log;
use crate::masters::{add_account, checked_name, ensure_bank, ensure_number};
use crate::ports::System;
use model::{AccountKind, BalanceSnapshot, BankAccount, Book, Date, Money, ParsedPocket, PeriodNote, RecurringIncome};

/// Longest note about a month.
const MAX_NOTE_LENGTH: usize = 120;
/// Kinds of [`PeriodNote`].
pub const NOTE_KINDS: [&str; 2] = ["income", "expense"];
/// Kinds of accounts that can be added by hand.
const MANUAL_KINDS: [AccountKind; 4] = [AccountKind::Bank, AccountKind::EWallet, AccountKind::Investment, AccountKind::Valuable];

/// A regular income as typed by the user.
#[derive(Clone, Debug)]
pub struct IncomeDraft {
    /// Who earns it.
    pub member_id: Option<String>,
    /// Where it arrives.
    pub bank_account_id: String,
    /// Income category.
    pub ledger_account_id: String,
    /// First month with this amount.
    pub effective_from: Date,
    /// Amount per month.
    pub amount: Money,
}

/// Lists the accounts whose balance only the user knows. (FSD 9.1)
///
/// Rules: a printed closing balance always wins, so accounts that have one are left out.
pub fn list_manual_accounts(book: &Book) -> Vec<&BankAccount> {
    let has_printed_balance = |account: &BankAccount| book.statement_balances.iter().filter(|balance| balance.closing_balance.is_some())
        .any(|balance| book.bank_account_numbers.iter().any(|number| number.id == balance.bank_account_number_id && number.bank_account_id == account.id));
    book.bank_accounts.iter().filter(|account| account.is_active && account.kind != AccountKind::CreditCard && !has_printed_balance(account)).collect()
}

/// Adds an account that has no statement, such as cash, gold or a vehicle. (FSD 9.2)
///
/// # Errors
/// Refuses an empty or used name, an unknown member and kinds that need statements.
pub fn add_manual_account(book: &mut Book, system: &dyn System, name: &str, kind: AccountKind, member_id: Option<String>) -> Result<String, AppError> {
    let name = checked_name(name)?;
    if !MANUAL_KINDS.contains(&kind) {
        return Err(AppError::new("invalid_argument"));
    }
    if member_id.as_ref().is_some_and(|id| book.member(id).is_none()) {
        return Err(AppError::new("member_not_found"));
    }
    if book.bank_accounts.iter().any(|account| account.name.eq_ignore_ascii_case(&name) && account.member_id == member_id) {
        return Err(AppError::new("account_name_taken"));
    }
    let bank = ensure_bank(book, system, &name, kind);
    let account_id = add_account(book, system, &bank, member_id, kind, &name, None);
    if let Some(account) = book.account_mut(&account_id) {
        account.is_required = false;
        account.is_confirmed = true;
    }
    ensure_number(book, system, &account_id, &ParsedPocket { number: None, label: name.clone(), opening_balance: None, closing_balance: None });
    add_audit_log(book, system, "account_added", &name);
    Ok(account_id)
}

/// Notes the balance of an account on a day. (FSD 9.2, `save_balance_snapshot`)
///
/// Rules: older balances stay, because they tell how the account grew. A second balance for the
/// same day replaces the first. Days after tomorrow are refused as a slip of the keyboard;
/// tomorrow is allowed because the clock runs in UTC.
///
/// # Errors
/// Refuses accounts whose statements print balances, negative balances and future days.
pub fn save_balance_snapshot(book: &mut Book, system: &dyn System, account_id: &str, day: Date, balance: Money) -> Result<(), AppError> {
    let name = list_manual_accounts(book).into_iter().find(|account| account.id == account_id).map(|account| account.name.clone()).ok_or(AppError::new("account_not_found"))?;
    if balance < Money::ZERO {
        return Err(AppError::new("unreadable_amount"));
    }
    if Date::parse_iso(system.now().get(..10).unwrap_or_default()).is_some_and(|today| day > today.next_day()) {
        return Err(AppError::new("date_in_future"));
    }
    book.balance_snapshots.retain(|snapshot| snapshot.bank_account_id != account_id || snapshot.snapshot_date != day);
    book.balance_snapshots.push(BalanceSnapshot { id: system.new_id(), bank_account_id: account_id.to_string(), balance, snapshot_date: day });
    add_audit_log(book, system, "balance_saved", &name);
    Ok(())
}

/// Removes a balance that was typed by mistake.
///
/// # Errors
/// Fails when it is gone already.
pub fn delete_balance_snapshot(book: &mut Book, system: &dyn System, id: &str) -> Result<(), AppError> {
    let position = book.balance_snapshots.iter().position(|snapshot| snapshot.id == id).ok_or(AppError::new("entry_not_found"))?;
    let snapshot = book.balance_snapshots.remove(position);
    let name = book.account(&snapshot.bank_account_id).map(|account| account.name.clone()).unwrap_or_default();
    add_audit_log(book, system, "balance_deleted", &name);
    Ok(())
}

/// Decides whether money missing from an account counts as spent there. (FSD 4.4)
///
/// # Errors
/// Fails when the account is gone.
pub fn set_estimated_spending(book: &mut Book, system: &dyn System, account_id: &str, is_estimated: bool) -> Result<(), AppError> {
    let account = book.account_mut(account_id).ok_or(AppError::new("account_not_found"))?;
    account.has_estimated_spending = is_estimated;
    let name = account.name.clone();
    add_audit_log(book, system, if is_estimated { "estimate_switched_on" } else { "estimate_switched_off" }, &name);
    Ok(())
}

/// Marks a pocket as part of the emergency fund, or takes the mark away. (FSD 8.1, `emergency_fund`)
///
/// # Errors
/// Fails when the pocket is gone.
pub fn set_emergency_fund(book: &mut Book, system: &dyn System, number_id: &str, is_emergency_fund: bool) -> Result<(), AppError> {
    let number = book.bank_account_numbers.iter_mut().find(|number| number.id == number_id).ok_or(AppError::new("account_not_found"))?;
    number.is_emergency_fund = is_emergency_fund;
    let label = number.label.clone();
    add_audit_log(book, system, if is_emergency_fund { "emergency_fund_marked" } else { "emergency_fund_unmarked" }, &label);
    Ok(())
}

/// Adds a regular income or changes one. (FSD 9.2, `save_recurring_income`)
///
/// Rules: it counts from its first month until a newer amount starts. A second amount for the
/// same earner, account, category and month replaces the first.
///
/// # Errors
/// Refuses amounts that are not above zero and unknown accounts, members or categories.
pub fn save_recurring_income(book: &mut Book, system: &dyn System, id: &str, draft: IncomeDraft) -> Result<(), AppError> {
    if draft.amount <= Money::ZERO {
        return Err(AppError::new("unreadable_amount"));
    }
    let account = book.account(&draft.bank_account_id).ok_or(AppError::new("account_not_found"))?;
    let (name, member_id) = (account.name.clone(), draft.member_id.or_else(|| account.member_id.clone()));
    if member_id.as_ref().is_some_and(|id| book.member(id).is_none()) {
        return Err(AppError::new("member_not_found"));
    }
    if find_category(book, &draft.ledger_account_id)?.account_type != "income" {
        return Err(AppError::new("category_not_found"));
    }
    if !id.is_empty() && !book.recurring_incomes.iter().any(|income| income.id == id) {
        return Err(AppError::new("entry_not_found"));
    }
    let income = RecurringIncome {
        id: if id.is_empty() { system.new_id() } else { id.to_string() },
        member_id, bank_account_id: draft.bank_account_id, ledger_account_id: draft.ledger_account_id, effective_from: draft.effective_from.first_of_month(), amount: draft.amount,
    };
    let is_same = |other: &RecurringIncome| (&other.member_id, &other.bank_account_id, &other.ledger_account_id, other.effective_from) == (&income.member_id, &income.bank_account_id, &income.ledger_account_id, income.effective_from);
    book.recurring_incomes.retain(|other| other.id != income.id && !is_same(other));
    book.recurring_incomes.push(income);
    add_audit_log(book, system, "income_saved", &name);
    Ok(())
}

/// Removes a regular income.
///
/// # Errors
/// Fails when it is gone already.
pub fn delete_recurring_income(book: &mut Book, system: &dyn System, id: &str) -> Result<(), AppError> {
    let position = book.recurring_incomes.iter().position(|income| income.id == id).ok_or(AppError::new("entry_not_found"))?;
    let income = book.recurring_incomes.remove(position);
    let name = book.account(&income.bank_account_id).map(|account| account.name.clone()).unwrap_or_default();
    add_audit_log(book, system, "income_deleted", &name);
    Ok(())
}

/// Writes why a month was unusual, or lets the app explain it again when the text is empty. (FSD 9.2, `save_period_note`)
///
/// # Errors
/// Refuses unreadable months, unknown kinds and texts that do not fit the chart.
pub fn save_period_note(book: &mut Book, system: &dyn System, period: &str, kind: &str, note: &str) -> Result<(), AppError> {
    let period = Date::parse_period(period).ok_or(AppError::new("invalid_period"))?.period();
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    if !NOTE_KINDS.contains(&kind) || note.chars().count() > MAX_NOTE_LENGTH {
        return Err(AppError::new("invalid_note"));
    }
    book.period_notes.retain(|other| other.period != period || other.kind != kind);
    let action = if note.is_empty() { "note_deleted" } else { "note_saved" };
    if !note.is_empty() {
        book.period_notes.push(PeriodNote { id: system.new_id(), period: period.clone(), kind: kind.to_string(), note });
    }
    add_audit_log(book, system, action, &period);
    Ok(())
}
