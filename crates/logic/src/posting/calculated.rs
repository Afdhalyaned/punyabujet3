//! Feature 4.4: entries no statement row stands for, such as opening balances and missing bills.

use super::rules::{CategorySource, calculated_key};
use super::{Head, Journal, Side};
use model::{AccountKind, BankAccount, Date, Money, StatementBalance};
use std::collections::BTreeMap;

/// Card bills repeat the bill of the month before rounded to whole rupiah.
const CARD_ROUNDING: Money = Money(100);

/// Adds all computed entries.
///
/// The order matters: balances are compared last, so they see everything posted before.
pub(super) fn post_calculated_entries(journal: &mut Journal<'_>) {
    post_coin_discounts(journal);
    post_recurring_incomes(journal);
    for account in &journal.book.bank_accounts {
        if account.kind == AccountKind::CreditCard {
            post_card_openings(journal, account);
        } else {
            post_statement_openings(journal, account);
        }
        post_balance_adjustments(journal, account);
    }
}

/// Gives back what GoPay coins paid. (FSD 4.4, `post_coin_discount`)
///
/// Why: the history lists purchases at full price, but coins covered a part of it.
/// Rules: a month downloaded twice counts once, and the more complete file wins.
fn post_coin_discounts(journal: &mut Journal<'_>) {
    let mut months: BTreeMap<(&str, Date), (Date, Money)> = BTreeMap::new();
    for file in &journal.book.statement_files {
        if let Some(discount) = file.totals.coin_discount {
            let month = months.entry((&file.bank_account_id, file.period_start)).or_insert((file.period_end, discount));
            if file.period_end >= month.0 {
                *month = (file.period_end, discount);
            }
        }
    }
    for ((account_id, _), (date, discount)) in months {
        let Some(account) = journal.book.account(account_id) else { continue };
        let number_id = journal.book.bank_account_numbers.iter().find(|number| number.bank_account_id == account_id).map(|number| number.id.clone());
        post_against(journal, account, number_id, date, discount, "other_expense", "calculated.coin_discount", "");
    }
}

/// Adds the salary of accounts without statements. (FSD 4.4, `post_recurring_income`)
///
/// Rules: once a month on the last day, from the first month on, up to the newest statement row.
/// Months that a statement covers are skipped, because the salary is in there. When the amount
/// changed, the newest one that already applies counts.
fn post_recurring_incomes(journal: &mut Journal<'_>) {
    let book = journal.book;
    let Some(last_day) = book.statement_lines.iter().map(|line| line.date).max() else { return };
    for (index, income) in book.recurring_incomes.iter().enumerate() {
        let Some(account) = book.account(&income.bank_account_id) else { continue };
        let is_same = |other: &&model::RecurringIncome| other.bank_account_id == income.bank_account_id && other.member_id == income.member_id && other.ledger_account_id == income.ledger_account_id;
        let replaced_from = book.recurring_incomes.iter().enumerate().filter(|(other, _)| *other != index).map(|(_, other)| other).filter(is_same)
            .map(|other| other.effective_from).filter(|from| *from > income.effective_from).min();
        let mut month = income.effective_from.first_of_month();
        while month.last_of_month() <= last_day && replaced_from.is_none_or(|from| month < from.first_of_month()) {
            let day = month.last_of_month();
            if !journal.coverage.is_account_covered(&account.id, day) {
                let number_id = book.bank_account_numbers.iter().find(|number| number.bank_account_id == account.id).map(|number| number.id.clone());
                let member_id = income.member_id.clone().or(account.member_id.clone());
                post_pair(journal, account, number_id, member_id, day, income.amount, &income.ledger_account_id, "calculated.recurring_income", "");
            }
            month = month.first_of_next_month();
        }
    }
}

/// Compares every printed opening balance with what is posted so far. (FSD 4.1, `post_opening_balance`)
///
/// Rules: the first difference is the balance the account had before. A later one means rows are
/// missing between two statements, so the user gets to see it unless it is tiny.
fn post_statement_openings(journal: &mut Journal<'_>, account: &BankAccount) {
    let book = journal.book;
    let review_min_amount = Money(book.setting_number("review_min_amount", 0) as i64);
    for number in book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id) {
        let mut periods: Vec<&StatementBalance> = book.statement_balances.iter().filter(|balance| balance.bank_account_number_id == number.id).collect();
        periods.sort_by_key(|period| (period.period_start, period.period_end));
        let mut is_first = true;
        for period in periods {
            let Some(opening) = period.opening_balance else { continue };
            let day_before = period.period_start.previous_day();
            let difference = opening - balance_on(journal, account, Some(&number.id), day_before);
            // A later difference belongs to the new statement, or the old one would no longer add up.
            let day = if is_first { day_before } else { period.period_start };
            let (key, text, reason) = if is_first { ("opening_balance", "calculated.opening_balance", "") } else { ("unexplained_difference", "calculated.missing_rows", "unexplained_balance") };
            let reason = if difference.abs() < review_min_amount { "" } else { reason };
            post_against(journal, account, Some(number.id.clone()), day, difference, key, text, reason);
            // Jago adds the balance of a revived pocket to the opening balance and prints it as a
            // row too. The reader lets that pass, so the double part is taken out here.
            if let Some(closing) = period.closing_balance {
                let excess = closing - opening - file_total(journal, period);
                post_against(journal, account, Some(number.id.clone()), period.period_end, excess, "unexplained_difference", "calculated.double_row", "");
            }
            is_first = false;
        }
    }
}

/// Posts the first bill of a card and the purchases of bills that are missing. (FSD 4.4, `post_missing_card_bill`)
///
/// Rules: purchases of a gap = old bill printed on the next one − last known bill + payments in between.
/// Compared from bill to bill, not by date, because a purchase may be billed a month later.
fn post_card_openings(journal: &mut Journal<'_>, account: &BankAccount) {
    let book = journal.book;
    for number in book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id) {
        let mut bills: Vec<&StatementBalance> = book.statement_balances.iter().filter(|balance| balance.bank_account_number_id == number.id).collect();
        bills.sort_by_key(|bill| (bill.period_end, bill.period_start));
        bills.dedup_by_key(|bill| bill.period_end);
        let mut previous: Option<&StatementBalance> = None;
        for bill in bills {
            let day = bill.period_start.previous_day();
            let opening = bill.opening_balance.unwrap_or_default();
            match previous {
                None => post_against(journal, account, Some(number.id.clone()), day, opening, "opening_balance", "calculated.opening_balance", ""),
                Some(last) => {
                    let paid = payments_between(journal, account, last.period_end, bill.period_start);
                    let difference = opening - last.closing_balance.unwrap_or_default() - paid;
                    if difference.abs() <= CARD_ROUNDING {
                        post_against(journal, account, Some(number.id.clone()), bill.period_start, difference, "bank_fees", "calculated.rounding", "");
                    } else if difference < Money::ZERO {
                        post_against(journal, account, Some(number.id.clone()), day, difference, "unspecified", "calculated.missing_card_bill", "missing_card_bill");
                    } else {
                        post_against(journal, account, Some(number.id.clone()), bill.period_start, difference, "unexplained_difference", "calculated.missing_rows", "unexplained_balance");
                    }
                }
            }
            previous = Some(bill);
        }
    }
}

/// Moves accounts to the balances the user typed in. (FSD 4.4, `post_balance_adjustment`)
///
/// Rules: accounts whose statements print balances ignore them. Money missing from an account
/// with estimated spending was spent there. Otherwise the first balance is what the account had
/// before, and later differences are growth for investments and valuables, or a question for
/// the user.
fn post_balance_adjustments(journal: &mut Journal<'_>, account: &BankAccount) {
    let book = journal.book;
    let has_printed_balance = book.statement_balances.iter().filter(|balance| balance.closing_balance.is_some())
        .any(|balance| book.bank_account_numbers.iter().any(|number| number.id == balance.bank_account_number_id && number.bank_account_id == account.id));
    if has_printed_balance {
        return;
    }
    let mut snapshots: Vec<_> = book.balance_snapshots.iter().filter(|snapshot| snapshot.bank_account_id == account.id).collect();
    snapshots.sort_by_key(|snapshot| snapshot.snapshot_date);
    let number_id = book.bank_account_numbers.iter().find(|number| number.bank_account_id == account.id).map(|number| number.id.clone());
    let mut previous_day: Option<Date> = None;
    for (index, snapshot) in snapshots.into_iter().enumerate() {
        let difference = snapshot.balance - balance_on(journal, account, None, snapshot.snapshot_date);
        let known_since = previous_day.replace(snapshot.snapshot_date);
        if account.has_estimated_spending && difference < Money::ZERO {
            post_estimated_spending(journal, account, number_id.clone(), known_since, snapshot.snapshot_date, difference);
            continue;
        }
        let (key, text, reason) = if index == 0 {
            ("opening_balance", "calculated.opening_balance", "")
        } else if matches!(account.kind, AccountKind::Investment | AccountKind::Valuable) {
            ("investment_gain", "calculated.value_change", "")
        } else {
            ("unexplained_difference", "calculated.balance_difference", "unexplained_balance")
        };
        post_against(journal, account, number_id.clone(), snapshot.snapshot_date, difference, key, text, reason);
    }
}

/// Spreads spending that only the balance reveals over the months in which it happened.
///
/// Why: the balance is typed in once, but the money was spent along the way. One lump on the
/// last day would make every month before it look too rich.
/// Rules: equal parts from the month after the previous balance, or from the first entry of the
/// account, up to the month of the new balance. The last part takes the rounding.
fn post_estimated_spending(journal: &mut Journal<'_>, account: &BankAccount, number_id: Option<String>, known_since: Option<Date>, until: Date, difference: Money) {
    let first_entry = journal.lines.iter().zip(&journal.line_dates).filter(|(line, _)| line.ledger_account_id == account.ledger_account_id).map(|(_, date)| *date).min();
    let mut month = known_since.map(|day| day.next_day().first_of_month()).or(first_entry.map(Date::first_of_month)).unwrap_or(until).min(until.first_of_month());
    let mut days = Vec::new();
    while month <= until {
        days.push(month.last_of_month().min(until));
        month = month.first_of_next_month();
    }
    let part = Money(difference.0 / days.len() as i64);
    let rounding = difference - Money(part.0 * days.len() as i64);
    for (index, day) in days.iter().enumerate() {
        let amount = if index + 1 == days.len() { part + rounding } else { part };
        post_against(journal, account, number_id.clone(), *day, amount, "estimated_spending", "calculated.estimated_spending", "");
    }
}

/// Posts an amount on an account against a built-in account. Nothing happens for zero.
#[allow(clippy::too_many_arguments, reason = "every caller sets all of them, a struct would only repeat the names")]
fn post_against(journal: &mut Journal<'_>, account: &BankAccount, number_id: Option<String>, date: Date, amount: Money, key: &str, text: &str, review_reason: &'static str) {
    let Some(ledger) = journal.book.ledger_by_key(key).filter(|_| amount != Money::ZERO) else { return };
    post_pair(journal, account, number_id, account.member_id.clone(), date, amount, &ledger.id, text, review_reason);
}

/// Posts an amount on an account and its other side on a category, the user's correction included.
#[allow(clippy::too_many_arguments, reason = "every caller sets all of them, a struct would only repeat the names")]
fn post_pair(journal: &mut Journal<'_>, account: &BankAccount, number_id: Option<String>, member_id: Option<String>, date: Date, amount: Money, ledger_id: &str, text: &str, review_reason: &'static str) {
    let key = calculated_key(journal.book, text, &account.id, number_id.as_deref(), date);
    let occurrence = journal.calculated_counts.entry(key.clone()).or_default();
    *occurrence += 1;
    let correction = journal.rules.find_calculated_override(&key, *occurrence);
    let ledger_id = correction.and_then(|item| item.ledger_account_id.as_deref()).unwrap_or(ledger_id);
    let usual_frequency = || journal.book.ledger_accounts.iter().find(|ledger| ledger.id == ledger_id).map(|ledger| ledger.frequency.clone()).unwrap_or_default();
    let head = Head {
        frequency: correction.map(|item| item.frequency.clone()).filter(|frequency| !frequency.is_empty()).unwrap_or_else(usual_frequency),
        review_reason: if correction.is_some_and(|item| item.is_reviewed) { "" } else { review_reason },
        note: correction.map(|item| item.note.clone()).unwrap_or_default(),
        ..Head::new(date, text, CategorySource::Calculated)
    };
    let money = Side { ledger_account_id: account.ledger_account_id.clone(), bank_account_id: Some(account.id.clone()), number_id, member_id: member_id.clone(), amount };
    let other = Side { ledger_account_id: ledger_id.to_string(), bank_account_id: None, number_id: None, member_id, amount: -amount };
    journal.add_entry(head, vec![money, other], &[]);
}

/// Adds up everything posted on an account, or one of its pockets, up to and including a day.
fn balance_on(journal: &Journal<'_>, account: &BankAccount, number_id: Option<&String>, day: Date) -> Money {
    journal.lines.iter().zip(&journal.line_dates)
        .filter(|(line, date)| **date <= day && line.ledger_account_id == account.ledger_account_id && (number_id.is_none() || line.bank_account_number_id.as_ref() == number_id))
        .map(|(line, _)| line.change()).sum()
}

/// Adds up the rows of one pocket in one file.
fn file_total(journal: &Journal<'_>, period: &StatementBalance) -> Money {
    let is_in = |id: &str| journal.file_rows.contains(&(period.statement_file_id.as_str(), id));
    journal.book.statement_lines.iter().filter(|line| line.bank_account_number_id == period.bank_account_number_id && is_in(&line.id)).map(|line| line.amount).sum()
}

/// Adds up card payments that only the paying account shows, strictly between two bills.
fn payments_between(journal: &Journal<'_>, account: &BankAccount, after: Date, before: Date) -> Money {
    let is_between = |id: &str| journal.entries.iter().any(|entry| entry.id == id && entry.category_source == CategorySource::OwnTransfer.as_str() && entry.entry_date > after && entry.entry_date < before);
    journal.lines.iter().filter(|line| line.ledger_account_id == account.ledger_account_id && is_between(&line.journal_entry_id)).map(model::JournalLine::change).sum()
}
