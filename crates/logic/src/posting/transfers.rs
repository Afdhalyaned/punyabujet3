//! Feature 4.3: recognise money that only moved between own accounts.

use super::rules::{RuleBook, RuleInput, has_keyword};
use crate::masters::{create_own_account, find_owner_by_exact_name, is_owner_part};
use crate::ports::System;
use model::{AccountKind, BankAccount, Book, Date, ReaderKind, StatementBalance, StatementLine};
use std::collections::HashMap;

/// Shortest digit run that can be an account number.
const MIN_NUMBER_LENGTH: usize = 6;
/// Shortest shared ending for numbers that banks wrap in a longer one, such as phone numbers.
const MIN_ENDING_LENGTH: usize = 9;
/// Minutes in one day.
const MINUTES_PER_DAY: i64 = 24 * 60;
/// First round between pockets of one account: both rows are written at the same moment.
const SAME_ACCOUNT_WINDOW: i64 = 5;
/// First round between two banks.
const BANK_WINDOW: i64 = 10;
/// First round for wallet top-ups, which some wallets date a day later.
const WALLET_WINDOW: i64 = MINUTES_PER_DAY;
/// First round for card payments, which appear on the bill days later.
const CARD_WINDOW: i64 = 4 * MINUTES_PER_DAY;
/// The second round accepts this distance, because some transfers arrive after a weekend.
const RETRY_WINDOW_MINUTES: i64 = 2 * MINUTES_PER_DAY;

/// The own account on the other side of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The account.
    pub account_id: String,
    /// The pocket, when the row names it.
    pub number_id: Option<String>,
}

/// A row that moves money between own accounts.
#[derive(Clone, Debug)]
pub struct Movement {
    /// Index into the book's rows.
    pub line: usize,
    /// The other side, when known.
    pub target: Option<Target>,
    /// How far apart the two sides may be in the first round.
    window_minutes: i64,
}

/// Finds rows that name one of the family's own accounts. (FSD 4.3, `detect_own_account`)
///
/// Rules: the number should be in the text. A number the user registered counts on its own, for wallets too. A
/// longer number that ends with it, or a phone number written another way, only counts when
/// the text also names the bank or the owner, because phone numbers appear in top-ups too.
/// Without any number, bank and full owner name together are enough when only one account fits.
pub fn detect_own_account(book: &Book, line: &StatementLine) -> Option<Target> {
    let runs: Vec<&str> = line.description.split(|letter: char| !letter.is_ascii_digit()).filter(|run| run.len() >= MIN_NUMBER_LENGTH).collect();
    let text = line.description.to_lowercase();
    if runs.is_empty() {
        return find_named_account(book, line, &text);
    }
    let mut exact = Vec::new();
    let mut similar = Vec::new();
    for number in book.bank_account_numbers.iter().filter(|number| number.id != line.bank_account_number_id && number.number.len() >= MIN_NUMBER_LENGTH) {
        let core = phone_core(&number.number);
        let is_exact = runs.contains(&number.number.as_str());
        let is_similar = runs.iter().any(|run| phone_core(run) == core || (core.len() >= MIN_ENDING_LENGTH && run.ends_with(core)));
        if !is_exact && !is_similar {
            continue;
        }
        let Some(account) = book.account(&number.bank_account_id) else { continue };
        let target = Target { account_id: account.id.clone(), number_id: Some(number.id.clone()) };
        let is_named = names_bank(book, account, &text);
        if is_named {
            return Some(target);
        }
        if is_exact && number.is_registered {
            return Some(target);
        }
        if is_exact { exact.push(target) } else if names_owner(book, account, &text) { similar.push(target) }
    }
    // A phone number may belong to several wallets. Without a bank name only a single hit is safe.
    let mut found = if exact.is_empty() { similar } else { exact };
    // Pulsa and electricity are bought for a number too, so a bare wallet number needs the owner's name.
    found.retain(|target| {
        let account = book.account(&target.account_id);
        account.is_some_and(|account| account.kind != AccountKind::EWallet || names_owner(book, account, &text) || is_wrapped_number(&runs))
    });
    if found.len() == 1 { found.pop() } else { None }
}

/// Finds the only own account whose bank and full owner name are both in a text without number.
fn find_named_account(book: &Book, line: &StatementLine, text: &str) -> Option<Target> {
    let names_fully = |account: &BankAccount| book.member_aliases.iter()
        .any(|alias| Some(&alias.member_id) == account.member_id.as_ref() && alias.printed_name.contains(' ') && text.contains(&alias.printed_name.to_lowercase()));
    let named: Vec<&BankAccount> = book.bank_accounts.iter()
        .filter(|account| account.id != line.bank_account_id && matches!(account.kind, AccountKind::Bank | AccountKind::EWallet))
        .filter(|account| names_bank(book, account, text) && names_fully(account)).collect();
    if let [only] = named.as_slice() { Some(Target { account_id: only.id.clone(), number_id: None }) } else { None }
}

/// Creates accounts that only show up as the target of transfers. (FSD 2.3 and 4.3)
///
/// Why: money sent to "own name + bank + number" has not been spent, even though nobody has
/// uploaded a statement of that account yet.
pub fn discover_own_accounts(book: &mut Book, system: &dyn System) {
    let mut candidates: Vec<(String, String, String)> = Vec::new();
    for line in &book.statement_lines {
        let parts: Vec<&str> = line.description.split(' ').collect();
        let is_number = |part: &&str| part.len() >= MIN_NUMBER_LENGTH && part.bytes().all(|byte| byte.is_ascii_digit());
        // References may follow behind the account number.
        let Some(position) = parts.iter().position(is_number) else { continue };
        let (words, number) = (&parts[..position], parts[position]);
        if detect_own_account(book, line).is_some() {
            continue;
        }
        // The longest name wins, so a cut-off family name is not taken for the start of a bank name.
        let split = (1..words.len()).rev().find_map(|end| Some((find_owner_by_exact_name(book, &words[..end].join(" "))?, words[end..].join(" "))));
        if let Some((member_id, bank)) = split && !candidates.iter().any(|(_, _, known)| known == number) {
            candidates.push((member_id, bank, number.to_string()));
        }
    }
    for (member_id, bank, number) in candidates {
        create_own_account(book, system, &member_id, &bank, &number);
    }
}

/// Lists all rows that move money between own accounts, with what is known about the other side.
///
/// Rules: a row that names an own account, or one that a movement rule points at a bank,
/// wallet or card. Investments are left out, they are posted straight to their account.
pub fn find_movements(book: &Book, rules: &RuleBook<'_>) -> Vec<Movement> {
    let mut movements = Vec::new();
    for (index, line) in book.statement_lines.iter().enumerate() {
        let Some(account) = book.account(&line.bank_account_id) else { continue };
        if account.kind == AccountKind::Investment {
            continue;
        }
        let input = RuleInput::new(line);
        // A corrected row and a fee keep their category, even when the text names an own account.
        if rules.has_final_category(line) || rules.is_settled_by_type(&input) {
            continue;
        }
        let rule = rules.find_movement_rule(&input);
        let group = rule.and_then(|rule| book.ledger_accounts.iter().find(|ledger| ledger.id == rule.ledger_account_id)).map(|ledger| ledger.key.as_str());
        let target = match group {
            Some("investment") => continue,
            Some("credit_card") => find_card(book, line),
            Some(_) => detect_own_account(book, line).or_else(|| find_pocket(book, line)),
            None => detect_own_account(book, line),
        };
        if target.is_none() && group.is_none() {
            continue;
        }
        let other_kind = target.as_ref().and_then(|target| book.account(&target.account_id)).map(|other| other.kind);
        let is_with = |kind| account.kind == kind || other_kind == Some(kind);
        let window_minutes = if is_with(AccountKind::CreditCard) {
            CARD_WINDOW
        } else if is_with(AccountKind::EWallet) {
            WALLET_WINDOW
        } else if target.as_ref().is_none_or(|target| target.account_id == account.id) {
            SAME_ACCOUNT_WINDOW
        } else {
            BANK_WINDOW
        };
        movements.push(Movement { line: index, target, window_minutes });
    }
    // Rows that name their partner choose first, so a vague one cannot take it away.
    movements.sort_by_key(|movement| movement.target.is_none());
    movements
}

/// Finds the pocket on the other side of a movement inside one account.
///
/// Rules: the text is the pocket's name, sometimes followed by the transaction type. A name that
/// is not known, because the pocket was renamed since, still proves that the money stayed inside.
fn find_pocket(book: &Book, line: &StatementLine) -> Option<Target> {
    let text = line.description.to_lowercase();
    let without_type = text.strip_suffix(&line.line_type.to_lowercase()).map(str::trim_end);
    let name = without_type.unwrap_or(&text);
    let pockets: Vec<_> = book.bank_account_numbers.iter()
        .filter(|number| number.bank_account_id == line.bank_account_id && number.id != line.bank_account_number_id && number.label.to_lowercase() == name).collect();
    if pockets.is_empty() && without_type.is_none_or(str::is_empty) {
        return None;
    }
    let number_id = if let [only] = pockets.as_slice() { Some(only.id.clone()) } else { None };
    Some(Target { account_id: line.bank_account_id.clone(), number_id })
}

/// Pairs the two sides of each transfer. (FSD 4.3, `match_transfers`)
///
/// Returns, for every row index that found its partner, the partner's row index.
///
/// Rules: opposite amounts on two different numbers, the nearest in time wins. The first round
/// uses the window of the transfer's kind, the second a wider one. When a side names its
/// partner, only that account fits. When neither does, both have to be known movements, and a
/// partner in the same account is preferred.
/// A row whose category the user chose is never taken as a partner.
pub fn match_transfers(book: &Book, rules: &RuleBook<'_>, movements: &[Movement]) -> HashMap<usize, usize> {
    let lines = &book.statement_lines;
    let minutes: Vec<i64> = lines.iter().map(minute_of).collect();
    let by_line: HashMap<usize, &Movement> = movements.iter().map(|movement| (movement.line, movement)).collect();
    let mut by_amount: HashMap<i64, Vec<usize>> = HashMap::new();
    for (index, line) in lines.iter().enumerate().filter(|(_, line)| !rules.has_final_category(line)) {
        by_amount.entry(line.amount.0).or_default().push(index);
    }
    let mut partners: HashMap<usize, usize> = HashMap::new();
    for is_retry in [false, true] {
        for movement in movements {
            if partners.contains_key(&movement.line) {
                continue;
            }
            let line = &lines[movement.line];
            let window = if is_retry { movement.window_minutes.max(RETRY_WINDOW_MINUTES) } else { movement.window_minutes };
            let candidates = by_amount.get(&-line.amount.0).into_iter().flatten().copied();
            let best = candidates
                .filter(|other| !partners.contains_key(other) && lines[*other].bank_account_number_id != line.bank_account_number_id)
                .filter(|other| fits_target(movement, &lines[*other]))
                .filter(|other| match (by_line.get(other), &movement.target) {
                    (Some(partner), _) => fits_target(partner, line),
                    (None, Some(_)) => book.account(&lines[*other].bank_account_id).is_some_and(|account| account.kind != AccountKind::Investment),
                    (None, None) => false,
                })
                .map(|other| (lines[other].bank_account_id != line.bank_account_id, (minutes[other] - minutes[movement.line]).abs(), other))
                .filter(|(_, distance, _)| *distance <= window)
                .min();
            if let Some((_, _, other)) = best {
                partners.insert(movement.line, other);
                partners.insert(other, movement.line);
            }
        }
    }
    partners
}

/// Pairs wallet purchases that another own account paid for with that account's row. (FSD 4.3, `merge_wallet_payment`)
///
/// Returns wallet row index to payer row index, `None` when the payer's row is missing.
///
/// Rules: the wallet names the bank as payment method. The payer's row has the same owner, day
/// and amount, and starts with the wallet's name.
pub fn match_wallet_payments(book: &Book) -> HashMap<usize, Option<usize>> {
    let lines = &book.statement_lines;
    let mut taken = Vec::new();
    let mut found = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(wallet) = book.account(&line.bank_account_id).filter(|account| account.kind == AccountKind::EWallet) else { continue };
        let Some(payer) = find_payer(book, wallet, line) else { continue };
        let start = format!("{} ", bank_name(book, wallet));
        let payment = lines.iter().enumerate().position(|(other, row)| {
            row.amount == line.amount && row.date == line.date && !taken.contains(&other) && row.description.starts_with(&start)
                && book.account(&row.bank_account_id).is_some_and(|account| account.member_id == payer.member_id && bank_name(book, account) == bank_name(book, payer))
        });
        taken.extend(payment);
        found.insert(index, payment);
    }
    found
}

/// Finds the own account that paid for a wallet purchase, by the bank named as payment method.
pub fn find_payer<'a>(book: &'a Book, wallet: &BankAccount, line: &StatementLine) -> Option<&'a BankAccount> {
    let method = line.payment_method.to_lowercase();
    if method.is_empty() {
        return None;
    }
    book.bank_accounts.iter()
        .filter(|account| account.id != wallet.id && account.kind != AccountKind::Investment && account.member_id == wallet.member_id)
        .find(|account| method.split_whitespace().any(|word| word == bank_name(book, account).to_lowercase()))
}

/// Which days each account and pocket is covered by statements.
pub struct Coverage<'a> {
    /// Periods per pocket.
    by_number: HashMap<&'a str, Vec<&'a StatementBalance>>,
    /// Periods per account.
    by_account: HashMap<&'a str, Vec<&'a StatementBalance>>,
}

impl<'a> Coverage<'a> {
    /// Collects the periods of all statements.
    pub fn new(book: &'a Book) -> Coverage<'a> {
        let accounts: HashMap<&str, &str> = book.bank_account_numbers.iter().map(|number| (number.id.as_str(), number.bank_account_id.as_str())).collect();
        let mut coverage = Coverage { by_number: HashMap::new(), by_account: HashMap::new() };
        for balance in &book.statement_balances {
            coverage.by_number.entry(&balance.bank_account_number_id).or_default().push(balance);
            if let Some(account_id) = accounts.get(balance.bank_account_number_id.as_str()) {
                coverage.by_account.entry(account_id).or_default().push(balance);
            }
        }
        coverage
    }

    /// Tells whether a statement of the target covers a day, so the other side must be in it.
    pub fn is_covered(&self, target: &Target, date: Date) -> bool {
        let periods = match &target.number_id {
            Some(id) => self.by_number.get(id.as_str()),
            None => self.by_account.get(target.account_id.as_str()),
        };
        has_day(periods, date)
    }

    /// Tells whether any statement of an account covers a day.
    pub fn is_account_covered(&self, account_id: &str, date: Date) -> bool {
        has_day(self.by_account.get(account_id), date)
    }
}

/// Checks a day against a list of periods.
fn has_day(periods: Option<&Vec<&StatementBalance>>, date: Date) -> bool {
    periods.is_some_and(|periods| periods.iter().any(|period| period.period_start <= date && date <= period.period_end))
}

/// Finds the credit card a payment row is for: by its last digits, or the only card there is.
fn find_card(book: &Book, line: &StatementLine) -> Option<Target> {
    let cards: Vec<&BankAccount> = book.bank_accounts.iter().filter(|account| account.kind == AccountKind::CreditCard).collect();
    let runs: Vec<&str> = line.description.split(|letter: char| !letter.is_ascii_digit()).filter(|run| !run.is_empty()).collect();
    let by_number = book.bank_account_numbers.iter().find(|number| runs.last() == Some(&number.number.as_str()) && cards.iter().any(|card| card.id == number.bank_account_id));
    if let Some(number) = by_number {
        return Some(Target { account_id: number.bank_account_id.clone(), number_id: Some(number.id.clone()) });
    }
    let [only] = cards.as_slice() else { return None };
    let number_id = book.bank_account_numbers.iter().find(|number| number.bank_account_id == only.id).map(|number| number.id.clone());
    Some(Target { account_id: only.id.clone(), number_id })
}

/// Tells whether a row is on the account and pocket a movement points at.
fn fits_target(movement: &Movement, line: &StatementLine) -> bool {
    movement.target.as_ref().is_none_or(|target| {
        target.account_id == line.bank_account_id && target.number_id.as_ref().is_none_or(|id| *id == line.bank_account_number_id)
    })
}

/// Returns the minute of a row on one endless clock. Rows without time count from midnight.
fn minute_of(line: &StatementLine) -> i64 {
    let (hours, minutes) = line.time.split_once(':').unwrap_or(("0", "0"));
    line.date.day_number() * MINUTES_PER_DAY + hours.parse::<i64>().unwrap_or(0) * 60 + minutes.parse::<i64>().unwrap_or(0)
}

/// Cuts the country code or leading zero, so `0812…`, `62812…` and `812…` are equal.
fn phone_core(number: &str) -> &str {
    number.strip_prefix("628").map(|_| &number[2..]).or_else(|| number.strip_prefix('0')).unwrap_or(number)
}

/// Tells whether one of the numbers is longer than any phone number, as virtual accounts are.
fn is_wrapped_number(runs: &[&str]) -> bool {
    /// Longest Indonesian phone number, country code included.
    const MAX_PHONE_LENGTH: usize = 14;
    runs.iter().any(|run| run.len() >= MAX_PHONE_LENGTH)
}

/// Tells whether a lowercase text holds a printed name of the account's owner.
fn names_owner(book: &Book, account: &BankAccount, text: &str) -> bool {
    book.member_aliases.iter().any(|alias| Some(&alias.member_id) == account.member_id.as_ref() && text.contains(&alias.printed_name.to_lowercase()))
}

/// Tells whether a lowercase text names the bank of an account.
///
/// Rules: an account from the Excel template carries its bank in its own name, as "BNI" or
/// "BNI Raka". The owner's name in it proves nothing about the bank.
fn names_bank(book: &Book, account: &BankAccount, text: &str) -> bool {
    if text.contains(&bank_name(book, account).to_lowercase()) || text.contains(&account.name.to_lowercase()) {
        return true;
    }
    if book.bank(&account.bank_id).is_none_or(|bank| bank.reader != ReaderKind::ExcelTemplate) {
        return false;
    }
    let words: Vec<&str> = account.name.split_whitespace().collect();
    let bank: Vec<&str> = words.iter().copied().filter(|word| !is_owner_part(book, account.member_id.as_ref(), "", word)).collect();
    !bank.is_empty() && has_keyword(text, &bank.join(" ").to_lowercase(), "word")
}

/// Returns the bank's name of an account.
fn bank_name<'a>(book: &'a Book, account: &BankAccount) -> &'a str {
    book.bank(&account.bank_id).map_or("", |bank| bank.name.as_str())
}

/// Finds the investment account a purchase row belongs to: same owner, and its name is in the text.
///
/// Another member's account never fits. Without an own one the purchase stays in the group.
pub fn find_investment_account<'a>(book: &'a Book, line: &StatementLine) -> Option<&'a BankAccount> {
    let text = line.description.to_lowercase();
    let owner = book.account(&line.bank_account_id).and_then(|account| account.member_id.clone());
    book.bank_accounts.iter().find(|account| account.kind == AccountKind::Investment && account.member_id == owner && text.contains(&bank_name(book, account).to_lowercase()))
}
