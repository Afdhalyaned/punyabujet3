//! Module 4: turn statement rows into balanced journal entries.
//!
//! The journal is always rebuilt as a whole from rows, rules and corrections. That way a new
//! rule or a late statement also improves everything recorded before it.

mod calculated;
pub mod rules;
pub mod transfers;

use crate::ports::System;
use model::{AccountKind, BankAccount, Book, Date, JournalEntry, JournalEntrySource, JournalLine, Money, StatementLine};
use rules::{Category, CategorySource, RuleBook, RuleInput};
use std::collections::{HashMap, HashSet};
use transfers::{Coverage, Target, find_investment_account, find_movements, match_transfers, match_wallet_payments};

/// Marks entries made by the app. Entries of the user are never touched.
const POSTED_BY_SYSTEM: &str = "system";
/// Key of the account for money whose destination statement is missing.
pub const UNTRACKED_KEY: &str = "untracked_transfer";

/// Rebuilds all journal entries of the app. (FSD 4.1)
///
/// Rules, in order: own accounts that only appear in transfers are created, transfers are
/// paired, every other row gets a category, and computed entries fill the known gaps.
pub fn rebuild_journals(book: &mut Book, system: &dyn System) {
    transfers::discover_own_accounts(book, system);
    let journal = {
        let mut journal = Journal::new(book, system);
        journal.post_statement_lines();
        calculated::post_calculated_entries(&mut journal);
        (journal.entries, journal.lines, journal.sources)
    };
    let removed: HashSet<String> = book.journal_entries.iter().filter(|entry| entry.posted_by == POSTED_BY_SYSTEM).map(|entry| entry.id.clone()).collect();
    book.journal_entries.retain(|entry| !removed.contains(&entry.id));
    book.journal_lines.retain(|line| !removed.contains(&line.journal_entry_id));
    book.journal_entry_sources.retain(|source| !removed.contains(&source.journal_entry_id));
    book.journal_entries.extend(journal.0);
    book.journal_lines.extend(journal.1);
    book.journal_entry_sources.extend(journal.2);
}

/// One side of an entry before it is stored. Plus is debit, minus is credit.
#[derive(Clone, Debug)]
struct Side {
    /// Bookkeeping account.
    ledger_account_id: String,
    /// Bank account behind it.
    bank_account_id: Option<String>,
    /// Pocket behind it.
    number_id: Option<String>,
    /// Owner.
    member_id: Option<String>,
    /// Signed amount.
    amount: Money,
}

/// Everything about an entry except its sides.
#[derive(Clone, Debug)]
struct Head {
    /// Day.
    date: Date,
    /// Month it is counted in.
    period: String,
    /// Description.
    description: String,
    /// Note.
    note: String,
    /// `monthly`, `occasional` or empty.
    frequency: String,
    /// What decided the category.
    source: CategorySource,
    /// Rule behind it.
    rule_id: Option<String>,
    /// Reason for a look, or empty.
    review_reason: &'static str,
}

impl Head {
    /// Starts a head for an entry without category.
    fn new(date: Date, description: &str, source: CategorySource) -> Head {
        Head {
            date,
            period: date.period(),
            description: description.to_string(),
            note: String::new(),
            frequency: String::new(),
            source,
            rule_id: None,
            review_reason: "",
        }
    }
}

/// The journal while it is being built.
struct Journal<'a> {
    /// The records it is built from.
    book: &'a Book,
    /// Ids.
    system: &'a dyn System,
    /// Rules, ready to use.
    rules: RuleBook<'a>,
    /// Days covered by statements.
    coverage: Coverage<'a>,
    /// Which file holds which row.
    file_rows: HashSet<(&'a str, &'a str)>,
    /// Finished entries.
    entries: Vec<JournalEntry>,
    /// Finished sides.
    lines: Vec<JournalLine>,
    /// Date of each finished side, in the same order.
    line_dates: Vec<Date>,
    /// Links to statement rows.
    sources: Vec<JournalEntrySource>,
    /// How often each key of a computed entry was used, so twins can be told apart.
    calculated_counts: HashMap<String, u32>,
}

impl<'a> Journal<'a> {
    /// Starts an empty journal.
    fn new(book: &'a Book, system: &'a dyn System) -> Journal<'a> {
        let file_rows = book.statement_file_lines.iter().map(|link| (link.statement_file_id.as_str(), link.statement_line_id.as_str())).collect();
        Journal { book, system, file_rows, rules: RuleBook::new(book), coverage: Coverage::new(book), entries: Vec::new(), lines: Vec::new(), line_dates: Vec::new(), sources: Vec::new(), calculated_counts: HashMap::new() }
    }

    /// Posts every statement row exactly once.
    ///
    /// Rows of investment accounts are not posted: the purchase is already in the row of the
    /// account that paid, and the value comes from the balances the user enters.
    fn post_statement_lines(&mut self) {
        let book = self.book;
        let movements = find_movements(book, &self.rules);
        let partners = match_transfers(book, &self.rules, &movements);
        let wallet_payments = match_wallet_payments(book);
        let mut targets: Vec<Option<Option<Target>>> = vec![None; book.statement_lines.len()];
        for movement in movements {
            targets[movement.line] = Some(movement.target);
        }
        let paid_elsewhere: HashSet<usize> = wallet_payments.values().flatten().copied().collect();
        for (index, line) in book.statement_lines.iter().enumerate() {
            let Some(account) = book.account(&line.bank_account_id) else { continue };
            if account.kind == AccountKind::Investment || paid_elsewhere.contains(&index) {
                continue;
            }
            if let Some(payment) = wallet_payments.get(&index) {
                self.post_wallet_payment(line, account, payment.map(|payment| &book.statement_lines[payment]));
            } else if let Some(partner) = partners.get(&index) {
                if index < *partner {
                    self.post_transfer(line, &book.statement_lines[*partner]);
                }
            } else if let Some(target) = targets[index].take() {
                self.post_open_transfer(line, account, target.as_ref());
            } else {
                self.post_category_or_investment(line, account);
            }
        }
    }

    /// Posts a transfer whose two sides are both known. (FSD 4.3)
    ///
    /// Rules: one entry when both sides have the same date. Otherwise the money is on its way
    /// for a few days, so each side gets its own date and the difference waits as untracked.
    fn post_transfer(&mut self, one: &StatementLine, other: &StatementLine) {
        let (from, to) = if one.amount < Money::ZERO { (one, other) } else { (other, one) };
        let (from_side, to_side) = (self.line_side(from), self.line_side(to));
        if from.date == to.date {
            self.add_entry(self.head_for(from, CategorySource::MatchedTransfer), vec![to_side, from_side], &[from, to]);
            return;
        }
        for (line, side) in [(from, from_side), (to, to_side)] {
            let waiting = Side { ledger_account_id: self.ledger_id(UNTRACKED_KEY), amount: -line.amount, bank_account_id: Some(to.bank_account_id.clone()), number_id: None, ..side.clone() };
            // Both halves belong to the receiver, so nobody's total keeps a leftover.
            let waiting = Side { member_id: self.owner_of(&to.bank_account_id), ..waiting };
            self.add_entry(self.head_for(line, CategorySource::MatchedTransfer), vec![side, waiting], &[line]);
        }
    }

    /// Posts a transfer to or from an own account whose other side was not found. (FSD 4.3)
    ///
    /// Rules:
    /// 0. The user said what it was for while the statement was missing: that category.
    /// 1. The other account's statement covers the day: something is off, so the user gets to see it.
    /// 2. A rule of the user or the note tells what it was for: that category.
    /// 3. Credit cards and accounts with a typed-in balance take it directly.
    /// 4. Otherwise it stays untracked until the statement arrives.
    fn post_open_transfer(&mut self, line: &StatementLine, account: &BankAccount, target: Option<&Target>) {
        if self.rules.find_override(line).is_some_and(|item| item.ledger_account_id.is_some()) {
            self.post_category(line, account, self.rules.resolve_category(line, &RuleInput::new(line)));
            return;
        }
        let is_covered = target.is_some_and(|target| self.coverage.is_covered(target, line.date));
        let other = target.and_then(|target| self.book.account(&target.account_id));
        let takes_directly = !is_covered && other.is_some_and(|other| other.kind == AccountKind::CreditCard || self.has_typed_balance(&other.id));
        if !is_covered && target.is_some() && let Some(category) = self.explain_own_transfer(line) {
            self.post_category(line, account, category);
            return;
        }
        let mut head = self.head_for(line, CategorySource::OwnTransfer);
        let ledger_account_id = match other {
            Some(other) if takes_directly => other.ledger_account_id.clone(),
            _ => self.ledger_id(UNTRACKED_KEY),
        };
        if (is_covered || target.is_none()) && !self.is_reviewed(line) {
            head.review_reason = "unmatched_transfer";
        }
        let side = Side {
            ledger_account_id,
            bank_account_id: target.map(|target| target.account_id.clone()),
            number_id: target.and_then(|target| target.number_id.clone()),
            member_id: other.map_or_else(|| account.member_id.clone(), |other| other.member_id.clone()),
            amount: -line.amount,
        };
        self.add_entry(head, vec![self.line_side(line), side], &[line]);
    }

    /// Finds out what a transfer to an own account was for, when somebody wrote it down.
    ///
    /// Rules: a note only explains money that went out. On money coming back it says where it
    /// came from, and counting it as income would count it twice.
    fn explain_own_transfer(&self, line: &StatementLine) -> Option<Category> {
        let input = RuleInput::new(line);
        let by_user = self.rules.find_explanation(line, &input, false).filter(|category| category.source == CategorySource::UserRule);
        let by_note = || self.rules.find_explanation(line, &input.only_note(), false).filter(|_| line.amount < Money::ZERO);
        by_user.or_else(by_note)
    }

    /// Posts a wallet purchase that another own account paid for. (FSD 4.3, `merge_wallet_payment`)
    ///
    /// The money leaves the payer, the merchant's name comes from the wallet. Without the
    /// payer's row the purchase still counts, and the user is asked to look.
    fn post_wallet_payment(&mut self, line: &StatementLine, wallet: &BankAccount, payment: Option<&StatementLine>) {
        let category = self.rules.resolve_category(line, &RuleInput::new(line));
        if let Some(payment) = payment {
            let side = self.line_side(payment);
            let member_id = side.member_id.clone();
            self.post_split(line, category, side, member_id, &[line, payment]);
            return;
        }
        let payer = transfers::find_payer(self.book, wallet, line);
        let side = Side {
            ledger_account_id: self.ledger_id(UNTRACKED_KEY),
            bank_account_id: payer.map(|payer| payer.id.clone()),
            number_id: None,
            member_id: wallet.member_id.clone(),
            amount: line.amount,
        };
        let category = Category { review_reason: "unmatched_transfer", ..category };
        self.post_split(line, category, side, wallet.member_id.clone(), &[line]);
    }

    /// Posts an investment purchase to its account, or any other row to its category.
    fn post_category_or_investment(&mut self, line: &StatementLine, account: &BankAccount) {
        let input = RuleInput::new(line);
        let is_corrected = self.rules.find_override(line).is_some_and(|item| item.ledger_account_id.is_some());
        let rule = if is_corrected { None } else { self.rules.find_movement_rule(&input) };
        let Some(rule) = rule else {
            let category = self.rules.resolve_category(line, &input);
            self.post_category(line, account, category);
            return;
        };
        let target = find_investment_account(self.book, line);
        let head = Head { rule_id: Some(rule.id.clone()), ..self.head_for(line, CategorySource::DefaultRule) };
        let side = Side {
            ledger_account_id: target.map_or_else(|| rule.ledger_account_id.clone(), |target| target.ledger_account_id.clone()),
            bank_account_id: target.map(|target| target.id.clone()),
            number_id: None,
            member_id: target.map_or_else(|| account.member_id.clone(), |target| target.member_id.clone()),
            amount: -line.amount,
        };
        self.add_entry(head, vec![self.line_side(line), side], &[line]);
    }

    /// Posts a row to an income or expense category.
    fn post_category(&mut self, line: &StatementLine, account: &BankAccount, category: Category) {
        let side = self.line_side(line);
        self.post_split(line, category, side, account.member_id.clone(), &[line]);
    }

    /// Posts money against a category, in the month it belongs to. (FSD 4.1, `split_period`)
    ///
    /// Rules: when the user moved it to another month, the money waits in between. Paid before
    /// it is used is a prepayment, used before it is paid is an open bill.
    fn post_split(&mut self, line: &StatementLine, category: Category, money: Side, member_id: Option<String>, sources: &[&StatementLine]) {
        let correction = self.rules.find_override(line);
        let head = Head {
            frequency: category.frequency,
            rule_id: category.rule_id,
            review_reason: if self.is_reviewed(line) { "" } else { category.review_reason },
            ..self.head_for(line, category.source)
        };
        let used_in = correction.and_then(|item| Date::parse_period(&item.period)).filter(|month| *month != line.date.first_of_month());
        let expense = Side { ledger_account_id: category.ledger_account_id, bank_account_id: None, number_id: None, member_id, amount: -money.amount };
        let Some(month) = used_in else {
            self.add_entry(head, vec![money, expense], sources);
            return;
        };
        let waiting_key = if month > line.date { "prepaid" } else { "accrued" };
        let waiting = Side { ledger_account_id: self.ledger_id(waiting_key), ..expense.clone() };
        let release = Side { amount: -waiting.amount, ..waiting.clone() };
        self.add_entry(Head { frequency: String::new(), review_reason: "", ..head.clone() }, vec![money, waiting], sources);
        self.add_entry(Head { date: month, period: month.period(), ..head }, vec![release, expense], sources);
    }

    /// Starts a head for a statement row. The user's own note wins over the bank's.
    fn head_for(&self, line: &StatementLine, source: CategorySource) -> Head {
        let note = match self.rules.find_override(line) {
            Some(item) if item.is_note_cleared || !item.note.is_empty() => item.note.clone(),
            _ => line.note.clone(),
        };
        Head { note, ..Head::new(line.date, &line.description, source) }
    }

    /// Tells whether the user already looked at a row.
    fn is_reviewed(&self, line: &StatementLine) -> bool {
        self.rules.find_override(line).is_some_and(|item| item.is_reviewed)
    }

    /// Returns the side of the account a row is on.
    fn line_side(&self, line: &StatementLine) -> Side {
        let account = self.book.account(&line.bank_account_id);
        Side {
            ledger_account_id: account.map(|account| account.ledger_account_id.clone()).unwrap_or_default(),
            bank_account_id: Some(line.bank_account_id.clone()),
            number_id: Some(line.bank_account_number_id.clone()),
            member_id: account.and_then(|account| account.member_id.clone()),
            amount: line.amount,
        }
    }

    /// Returns the owner of an account.
    fn owner_of(&self, account_id: &str) -> Option<String> {
        self.book.account(account_id).and_then(|account| account.member_id.clone())
    }

    /// Tells whether the user typed in a balance for an account.
    fn has_typed_balance(&self, account_id: &str) -> bool {
        self.book.balance_snapshots.iter().any(|snapshot| snapshot.bank_account_id == account_id)
    }

    /// Returns the id of a built-in account.
    fn ledger_id(&self, key: &str) -> String {
        self.book.ledger_by_key(key).map(|ledger| ledger.id.clone()).unwrap_or_default()
    }

    /// Stores an entry with its sides and links. Sides of zero are left out.
    ///
    /// Panics in tests when debit and credit differ, because that is a mistake in this module.
    /// The reports check the same thing for the user, see `reports::run_ledger_checks`.
    fn add_entry(&mut self, head: Head, sides: Vec<Side>, sources: &[&StatementLine]) {
        debug_assert_eq!(sides.iter().map(|side| side.amount).sum::<Money>(), Money::ZERO, "entry is balanced");
        let id = self.system.new_id();
        for side in sides.into_iter().filter(|side| side.amount != Money::ZERO) {
            self.line_dates.push(head.date);
            self.lines.push(JournalLine {
                id: self.system.new_id(),
                journal_entry_id: id.clone(),
                ledger_account_id: side.ledger_account_id,
                bank_account_id: side.bank_account_id,
                bank_account_number_id: side.number_id,
                member_id: side.member_id,
                debit: side.amount.max(Money::ZERO),
                credit: (-side.amount).max(Money::ZERO),
            });
        }
        self.sources.extend(sources.iter().map(|line| JournalEntrySource { journal_entry_id: id.clone(), statement_line_id: line.id.clone() }));
        self.entries.push(JournalEntry {
            id,
            posting_rule_id: head.rule_id,
            entry_date: head.date,
            period: head.period,
            description: head.description,
            note: head.note,
            frequency: head.frequency,
            posted_by: POSTED_BY_SYSTEM.to_string(),
            category_source: head.source.as_str().to_string(),
            status: if head.review_reason.is_empty() { "posted" } else { "needs_review" }.to_string(),
            review_reason: head.review_reason.to_string(),
        });
    }
}
