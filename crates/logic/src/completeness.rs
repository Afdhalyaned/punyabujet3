//! Feature 3.7: which months are covered by statements.

use model::{AccountKind, BankAccount, Book, Date, Money, ReaderKind, StatementBalance};

/// Months shown at most, one year plus two months of context.
const MAX_MONTHS: usize = 14;

/// How well one month of one account is covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonthState {
    /// Before the account's first statement, so nothing is expected.
    NotStarted,
    /// No statement touches this month.
    Missing,
    /// Covered only up to this day.
    Partial(Date),
    /// Fully covered.
    Complete,
}

/// One account with the state of every month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountCoverage {
    /// The account.
    pub account_id: String,
    /// One state per month of [`Coverage::months`].
    pub states: Vec<MonthState>,
}

/// The coverage table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// First day of each month, oldest first.
    pub months: Vec<Date>,
    /// One row per account that has statements.
    pub accounts: Vec<AccountCoverage>,
    /// Newest month in which every required account is complete.
    pub last_complete_month: Option<Date>,
    /// Required accounts with months without any statement between two that have one.
    pub gaps: Vec<(String, Vec<Date>)>,
}

impl Coverage {
    /// Tells whether every required account is complete in a month. Months outside the table count as complete.
    pub fn is_complete(&self, book: &Book, month: Date) -> bool {
        self.months.iter().position(|other| *other == month).is_none_or(|index| is_month_complete(book, &self.accounts, index))
    }
}

/// Builds the coverage table. (FSD 3.7)
///
/// Rules: a new account counts from the month of its first statement, so adding one never
/// makes older months look incomplete.
pub fn build_coverage(book: &Book) -> Coverage {
    // A card bill belongs to the month it was printed in, so its earlier start opens no month.
    let card_numbers: Vec<&String> = book.bank_account_numbers.iter()
        .filter(|number| book.account(&number.bank_account_id).is_some_and(|account| account.kind == AccountKind::CreditCard)).map(|number| &number.id).collect();
    let first_day = |balance: &StatementBalance| if card_numbers.contains(&&balance.bank_account_number_id) { balance.period_end } else { balance.period_start };
    let Some(first) = book.statement_balances.iter().map(|balance| first_day(balance).first_of_month()).min() else {
        return Coverage::default();
    };
    let last = book.statement_balances.iter().map(|balance| balance.period_end.first_of_month()).max().unwrap_or(first);
    let mut months = vec![first];
    while months[months.len() - 1] < last {
        months.push(months[months.len() - 1].first_of_next_month());
    }
    months.drain(..months.len().saturating_sub(MAX_MONTHS));

    let mut accounts = Vec::new();
    for account in book.bank_accounts.iter().filter(|account| account.is_active) {
        let numbers = group_balances(book, account);
        if !numbers.is_empty() {
            let states = months.iter().map(|month| account_state(book, account.kind, &numbers, *month)).collect();
            accounts.push(AccountCoverage { account_id: account.id.clone(), states });
        }
    }
    let is_required = |coverage: &&AccountCoverage| book.account(&coverage.account_id).is_some_and(|account| account.is_required);
    let last_complete_month = months.iter().enumerate().rev().find(|(index, _)| is_month_complete(book, &accounts, *index)).map(|(_, month)| *month);
    let gaps = accounts.iter().filter(is_required).map(|coverage| (coverage.account_id.clone(), find_gaps(&months, &coverage.states))).filter(|(_, gaps)| !gaps.is_empty()).collect();
    Coverage { months, accounts, last_complete_month, gaps }
}

/// Tells whether all required accounts that exist by then are complete, and at least one is.
fn is_month_complete(book: &Book, accounts: &[AccountCoverage], index: usize) -> bool {
    let is_required = |coverage: &&AccountCoverage| book.account(&coverage.account_id).is_some_and(|account| account.is_required);
    let states: Vec<MonthState> = accounts.iter().filter(is_required).map(|coverage| coverage.states[index]).collect();
    states.contains(&MonthState::Complete) && states.iter().all(|state| matches!(state, MonthState::Complete | MonthState::NotStarted))
}

/// Lists the missing months that lie between two covered ones.
fn find_gaps(months: &[Date], states: &[MonthState]) -> Vec<Date> {
    let last_covered = states.iter().rposition(|state| matches!(state, MonthState::Complete | MonthState::Partial(_))).unwrap_or(0);
    months.iter().zip(states).take(last_covered).filter(|(_, state)| **state == MonthState::Missing).map(|(month, _)| *month).collect()
}

/// Collects the balances of an account, one list per active number.
fn group_balances<'a>(book: &'a Book, account: &BankAccount) -> Vec<Vec<&'a StatementBalance>> {
    book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id && number.is_active)
        .map(|number| book.statement_balances.iter().filter(|balance| balance.bank_account_number_id == number.id).collect::<Vec<_>>())
        .filter(|balances| !balances.is_empty()).collect()
}

/// Joins the states of all numbers of an account into one.
///
/// Rules: one incomplete pocket makes the whole account incomplete, and the earliest end is shown.
/// A closed pocket is not waited for, because banks leave it out of later statements. It counts as
/// closed when a statement of the whole account no longer lists it, or when it was empty at the
/// end while another pocket goes on.
fn account_state(book: &Book, kind: AccountKind, numbers: &[Vec<&StatementBalance>], month: Date) -> MonthState {
    let state_of = |balances: &Vec<&StatementBalance>| if kind == AccountKind::CreditCard { bill_state(balances, month) } else { number_state(balances, month) };
    let goes_on = numbers.iter().any(|balances| matches!(state_of(balances), MonthState::Complete | MonthState::Partial(_)));
    let has_whole_statement = numbers.iter().flatten().any(|balance| balance.period_start <= month.last_of_month() && balance.period_end >= month && lists_all_pockets(book, balance));
    let is_closed = |balances: &Vec<&StatementBalance>| goes_on && (has_whole_statement || was_emptied(balances)) && balances.iter().all(|balance| balance.period_end < month);
    let states: Vec<MonthState> = numbers.iter().filter(|balances| !is_closed(balances))
        .map(state_of).filter(|state| *state != MonthState::NotStarted).collect();
    if states.is_empty() {
        return MonthState::NotStarted;
    }
    if states.iter().all(|state| *state == MonthState::Missing) {
        return MonthState::Missing;
    }
    let earliest_end = states.iter().filter_map(|state| if let MonthState::Partial(day) = state { Some(*day) } else { None }).min();
    match earliest_end {
        Some(day) => MonthState::Partial(day),
        None if states.contains(&MonthState::Missing) => MonthState::Partial(month),
        None => MonthState::Complete,
    }
}

/// Tells whether a number was empty at the end of its last statement.
fn was_emptied(balances: &[&StatementBalance]) -> bool {
    balances.iter().max_by_key(|balance| (balance.period_end, balance.period_start)).is_some_and(|last| last.closing_balance == Some(Money::ZERO))
}

/// Tells whether a balance comes from a statement that always lists every open pocket.
fn lists_all_pockets(book: &Book, balance: &StatementBalance) -> bool {
    book.statement_files.iter().any(|file| file.id == balance.statement_file_id && file.reader == ReaderKind::JagoMonthly)
}

/// Checks whether the periods of one number cover a month without a gap.
fn number_state(balances: &[&StatementBalance], month: Date) -> MonthState {
    let end = month.last_of_month();
    if balances.iter().all(|balance| balance.period_start > end) {
        return MonthState::NotStarted;
    }
    let mut periods: Vec<(Date, Date)> = balances.iter().map(|balance| (balance.period_start, balance.period_end)).filter(|(from, to)| *from <= end && *to >= month).collect();
    if periods.is_empty() {
        return MonthState::Missing;
    }
    periods.sort();
    // The first day that still needs a statement moves forward as long as the periods connect.
    let mut open_day = month;
    for (from, to) in &periods {
        if *from > open_day {
            break;
        }
        open_day = open_day.max(to.next_day());
    }
    let latest_end = periods.iter().map(|(_, to)| *to).max().unwrap_or(month);
    if open_day > end { MonthState::Complete } else { MonthState::Partial(latest_end.min(end)) }
}

/// Checks a credit card month: complete when a bill was printed in it.
fn bill_state(balances: &[&StatementBalance], month: Date) -> MonthState {
    let printed: Vec<Date> = balances.iter().map(|balance| balance.period_end.first_of_month()).collect();
    if printed.contains(&month) {
        MonthState::Complete
    } else if printed.iter().all(|other| *other > month) {
        MonthState::NotStarted
    } else {
        MonthState::Missing
    }
}
