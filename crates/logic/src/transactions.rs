//! Feature 5.1: every movement of money as one row, with search and filters.

use crate::posting::UNTRACKED_KEY;
use crate::posting::rules::{CategorySource, calculated_key};
use model::{AccountKind, Book, Date, JournalEntry, JournalLine, LedgerAccount, Money, SavedFilter, StatementLine};
use std::collections::{HashMap, HashSet};

/// Saved filter combinations kept per profile.
const MAX_SAVED_FILTERS: usize = 30;

/// What kind of movement a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionKind {
    /// Spending, or a refund of it.
    Expense,
    /// Income.
    Income,
    /// Into or out of an investment.
    Investment,
    /// Between own accounts.
    Transfer,
    /// To or from an own account without a statement.
    Untracked,
    /// Opening balances, value changes and unexplained differences.
    Adjustment,
}

impl TransactionKind {
    /// Every kind.
    pub const ALL: [TransactionKind; 6] = [
        TransactionKind::Expense, TransactionKind::Income, TransactionKind::Investment, TransactionKind::Transfer, TransactionKind::Untracked, TransactionKind::Adjustment,
    ];

    /// Returns the code used by the screen.
    pub fn as_str(self) -> &'static str {
        match self {
            TransactionKind::Expense => "expense",
            TransactionKind::Income => "income",
            TransactionKind::Investment => "investment",
            TransactionKind::Transfer => "transfer",
            TransactionKind::Untracked => "untracked",
            TransactionKind::Adjustment => "adjustment",
        }
    }
}

/// One side of a movement as shown on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// Account id.
    pub account_id: String,
    /// Account name.
    pub account_name: String,
    /// Pocket id, or empty.
    pub number_id: String,
    /// Pocket name, or empty when the account has only one.
    pub pocket: String,
}

/// One row of the list. Transfers and split payments are one row, too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    /// Key for corrections: the hash of the row, or the key of a computed entry.
    pub key: String,
    /// Twin number that belongs to the key.
    pub occurrence: u32,
    /// Day the money moved.
    pub date: Date,
    /// `HH:MM` or empty.
    pub time: String,
    /// Description. Computed entries hold a text key that starts with `calculated.`.
    pub description: String,
    /// Description of the row the money left from, when it differs.
    pub raw_description: String,
    /// Note.
    pub note: String,
    /// Account the money is on.
    pub place: Place,
    /// Other own account of a transfer or investment.
    pub other_place: Option<Place>,
    /// Owner.
    pub member_id: Option<String>,
    /// Kind of movement.
    pub kind: TransactionKind,
    /// Category id, empty for transfers.
    pub category_id: String,
    /// Category name, empty for transfers.
    pub category_name: String,
    /// Plus is money in, minus is money out. Transfers are always positive.
    pub amount: Money,
    /// `monthly`, `occasional` or empty.
    pub frequency: String,
    /// Month it is counted in.
    pub period: String,
    /// What decided the category.
    pub source: String,
    /// Reason for a look, or empty.
    pub review_reason: String,
    /// Whether the user corrected it.
    pub is_corrected: bool,
}

/// Conditions of the list. Empty ones do not limit anything, and all others must hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each field is a filter with the same name in the FSD")]
pub struct TransactionFilter {
    pub text: String,
    pub month: String,
    pub first_date: Option<Date>,
    pub last_date: Option<Date>,
    pub period: String,
    /// First month it belongs to, or empty.
    pub first_period: String,
    /// Last month it belongs to, or empty.
    pub last_period: String,
    pub member_id: String,
    pub account_id: String,
    pub number_id: String,
    pub kind: String,
    pub category_id: String,
    pub frequency: String,
    pub min_amount: Option<Money>,
    pub max_amount: Option<Money>,
    pub is_review_only: bool,
}

/// Totals of a filtered list. Transfers and adjustments are left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransactionTotals {
    /// Income.
    pub total_in: Money,
    /// Spending, as a positive amount.
    pub total_out: Money,
}

/// Lists all transactions, newest first. (FSD 5.1)
///
/// Rules: entries that stand for the same statement row become one transaction. That joins a
/// payment with the month it is counted in, and the wallet's row with the payer's.
pub fn list_transactions(book: &Book) -> Vec<Transaction> {
    let builder = Builder::new(book);
    let mut groups: Vec<(Option<&StatementLine>, Vec<&JournalEntry>)> = Vec::new();
    let mut by_line: HashMap<&str, usize> = HashMap::new();
    for entry in &book.journal_entries {
        let line = builder.sources.get(entry.id.as_str()).and_then(|ids| ids.first()).copied();
        match line.and_then(|line| by_line.get(line.id.as_str())) {
            Some(index) => groups[*index].1.push(entry),
            None => {
                if let Some(line) = line {
                    by_line.insert(&line.id, groups.len());
                }
                groups.push((line, vec![entry]));
            }
        }
    }
    let mut transactions: Vec<Transaction> = groups.iter().filter_map(|(line, entries)| builder.build(*line, entries)).collect();
    // Twins among computed entries are numbered in the order in which they were posted.
    let mut counts: HashMap<String, u32> = HashMap::new();
    for row in transactions.iter_mut().filter(|row| row.occurrence == 0) {
        let count = counts.entry(row.key.clone()).or_default();
        *count += 1;
        row.occurrence = *count;
    }
    let corrected: HashSet<(&str, u32)> = book.posting_overrides.iter().map(|item| (item.dedup_key.as_str(), item.occurrence)).collect();
    for row in &mut transactions {
        row.is_corrected = corrected.contains(&(row.key.as_str(), row.occurrence));
    }
    transactions.sort_by(|a, b| (b.date, &b.time, &b.description, &b.key, b.occurrence).cmp(&(a.date, &a.time, &a.description, &a.key, a.occurrence)));
    transactions
}

/// Keeps the transactions that fit all filters. (FSD 5.1, `search_transactions`)
///
/// Rules: words are looked up in description, note, category and account names. A number also
/// finds that exact amount.
pub fn search_transactions(transactions: Vec<Transaction>, filter: &TransactionFilter) -> Vec<Transaction> {
    let text = filter.text.trim().to_lowercase();
    let digits: String = text.chars().filter(|letter| !matches!(letter, '.' | ' ')).collect::<String>().trim_start_matches("rp").to_string();
    let searched_amount = Money::parse_indonesian(&digits);
    let fits = |wanted: &str, actual: &str| wanted.is_empty() || wanted == actual;
    transactions.into_iter().filter(|row| {
        let other = row.other_place.clone().unwrap_or_default();
        let has_text = || {
            let texts = [&row.description, &row.raw_description, &row.note, &row.category_name, &row.place.account_name, &row.place.pocket, &other.account_name, &other.pocket];
            texts.iter().any(|content| content.to_lowercase().contains(&text)) || searched_amount.is_some_and(|amount| amount.abs() == row.amount.abs())
        };
        (text.is_empty() || has_text())
            && fits(&filter.month, &row.date.period())
            && filter.first_date.is_none_or(|day| row.date >= day)
            && filter.last_date.is_none_or(|day| row.date <= day)
            && fits(&filter.period, &row.period)
            && (filter.first_period.is_empty() || row.period >= filter.first_period)
            && (filter.last_period.is_empty() || row.period <= filter.last_period)
            && fits(&filter.member_id, row.member_id.as_deref().unwrap_or_default())
            && (filter.account_id.is_empty() || filter.account_id == row.place.account_id || filter.account_id == other.account_id)
            && (filter.number_id.is_empty() || filter.number_id == row.place.number_id || filter.number_id == other.number_id)
            && fits(&filter.kind, row.kind.as_str())
            && fits(&filter.category_id, &row.category_id)
            && fits(&filter.frequency, &row.frequency)
            && filter.min_amount.is_none_or(|amount| row.amount.abs() >= amount)
            && filter.max_amount.is_none_or(|amount| row.amount.abs() <= amount)
            && (!filter.is_review_only || !row.review_reason.is_empty())
    }).collect()
}

/// Adds up income and spending of a list.
pub fn sum_transactions(transactions: &[Transaction]) -> TransactionTotals {
    let sum = |kind| transactions.iter().filter(|row| row.kind == kind).map(|row| row.amount).sum::<Money>();
    TransactionTotals { total_in: sum(TransactionKind::Income), total_out: -sum(TransactionKind::Expense) }
}

/// Saves a filter combination under a name. The same name replaces the old one. (FSD 5.1, `save_filter`)
///
/// # Errors
/// Refuses an empty name and more than 30 combinations.
pub fn save_filter(book: &mut Book, system: &dyn crate::ports::System, name: &str, criteria: &str) -> Result<(), crate::AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::AppError::new("invalid_name"));
    }
    if let Some(existing) = book.saved_filters.iter_mut().find(|filter| filter.name.eq_ignore_ascii_case(name)) {
        existing.criteria = criteria.to_string();
        return Ok(());
    }
    if book.saved_filters.len() >= MAX_SAVED_FILTERS {
        return Err(crate::AppError::new("too_many_filters"));
    }
    book.saved_filters.push(SavedFilter { id: system.new_id(), name: name.to_string(), criteria: criteria.to_string() });
    Ok(())
}

/// Lookup tables for building transactions.
struct Builder<'a> {
    /// The records.
    book: &'a Book,
    /// Journal lines by entry.
    lines: HashMap<&'a str, Vec<&'a JournalLine>>,
    /// Bookkeeping accounts by id.
    ledgers: HashMap<&'a str, &'a LedgerAccount>,
    /// Statement rows by entry, in the order they were linked.
    sources: HashMap<&'a str, Vec<&'a StatementLine>>,
    /// Pockets per account.
    pocket_counts: HashMap<&'a str, usize>,
}

impl<'a> Builder<'a> {
    /// Prepares the tables.
    fn new(book: &'a Book) -> Builder<'a> {
        let rows: HashMap<&str, &StatementLine> = book.statement_lines.iter().map(|line| (line.id.as_str(), line)).collect();
        let mut builder = Builder {
            book,
            lines: HashMap::new(),
            ledgers: book.ledger_accounts.iter().map(|ledger| (ledger.id.as_str(), ledger)).collect(),
            sources: HashMap::new(),
            pocket_counts: HashMap::new(),
        };
        for line in &book.journal_lines {
            builder.lines.entry(&line.journal_entry_id).or_default().push(line);
        }
        for source in &book.journal_entry_sources {
            builder.sources.entry(&source.journal_entry_id).or_default().extend(rows.get(source.statement_line_id.as_str()));
        }
        for number in &book.bank_account_numbers {
            *builder.pocket_counts.entry(&number.bank_account_id).or_default() += 1;
        }
        builder
    }

    /// Builds one transaction from the entries of one statement row, or from one computed entry.
    ///
    /// Rules: income or expense decides the kind. Otherwise two own accounts make a transfer or
    /// an investment, a missing statement makes it untracked, and the rest is an adjustment.
    fn build(&self, line: Option<&StatementLine>, entries: &[&JournalEntry]) -> Option<Transaction> {
        let first = entries.first()?;
        let sides: Vec<&JournalLine> = entries.iter().flat_map(|entry| self.lines.get(entry.id.as_str()).into_iter().flatten()).copied().collect();
        let type_of = |side: &JournalLine| self.ledgers.get(side.ledger_account_id.as_str()).map_or("", |ledger| ledger.account_type.as_str());
        let is_money = |side: &&JournalLine| self.account_of(side).is_some_and(|account| account.ledger_account_id == side.ledger_account_id);
        let money: Vec<&JournalLine> = sides.iter().copied().filter(|side| is_money(side)).collect();
        let category = sides.iter().copied().find(|side| matches!(type_of(side), "income" | "expense"));
        // The entry that carries the category also carries its month, frequency and reason.
        let main = entries.iter().find(|entry| category.is_some_and(|side| side.journal_entry_id == entry.id)).unwrap_or(first);
        let untracked = sides.iter().copied().find(|side| self.key_of(side) == UNTRACKED_KEY);
        let is_investment = sides.iter().any(|side| self.key_of(side) == "investment" || self.account_of(side).is_some_and(|account| account.kind == AccountKind::Investment && account.ledger_account_id == side.ledger_account_id));

        let from = money.iter().copied().find(|side| side.credit > Money::ZERO);
        let to = money.iter().copied().find(|side| side.debit > Money::ZERO);
        let own = match line {
            Some(line) => money.iter().copied().find(|side| side.bank_account_id.as_ref() == Some(&line.bank_account_id)).or(from).or(to),
            None => from.or(to),
        }.or(untracked)?;
        let other = money.iter().copied().find(|side| side.id != own.id).or(untracked.filter(|side| side.id != own.id));
        let kind = if let Some(side) = category {
            if type_of(side) == "income" { TransactionKind::Income } else { TransactionKind::Expense }
        } else if is_investment && line.is_some() {
            TransactionKind::Investment
        } else if money.len() > 1 || first.category_source == CategorySource::MatchedTransfer.as_str() {
            TransactionKind::Transfer
        } else if untracked.is_some() {
            TransactionKind::Untracked
        } else {
            TransactionKind::Adjustment
        };
        let ledger = category.and_then(|side| self.ledgers.get(side.ledger_account_id.as_str()));
        let amount = match category {
            Some(side) => -side.change(),
            None => own.change(),
        };
        let (key, occurrence) = match line {
            Some(line) => (line.dedup_key.clone(), line.occurrence),
            None => (calculated_key(self.book, &first.description, own.bank_account_id.as_deref().unwrap_or_default(), own.bank_account_number_id.as_deref(), first.entry_date), 0),
        };
        let raw = self.sources.get(first.id.as_str()).and_then(|rows| rows.last()).filter(|row| row.description != first.description);
        let keep_sign = category.is_some() || kind == TransactionKind::Adjustment;
        Some(Transaction {
            is_corrected: false,
            key,
            occurrence,
            date: line.map_or(first.entry_date, |line| line.date),
            time: line.map(|line| line.time.clone()).unwrap_or_default(),
            description: main.description.clone(),
            raw_description: raw.map(|row| row.description.clone()).unwrap_or_default(),
            note: main.note.clone(),
            // For transfers the row reads "from → to", whichever row it was built from.
            place: self.place(if keep_sign { own } else { from.unwrap_or(own) }),
            other_place: if keep_sign { None } else { self.find_other(from.unwrap_or(own), to, other) },
            member_id: category.unwrap_or(own).member_id.clone(),
            kind,
            category_id: ledger.map(|ledger| ledger.id.clone()).unwrap_or_default(),
            category_name: ledger.map(|ledger| ledger.name.clone()).unwrap_or_default(),
            amount: if keep_sign { amount } else { amount.abs() },
            frequency: main.frequency.clone(),
            period: main.period.clone(),
            source: main.category_source.clone(),
            review_reason: entries.iter().map(|entry| entry.review_reason.as_str()).find(|reason| !reason.is_empty()).unwrap_or_default().to_string(),
        })
    }

    /// Returns the receiving place of a transfer, or the account whose statement is missing.
    fn find_other(&self, shown: &JournalLine, to: Option<&JournalLine>, other: Option<&JournalLine>) -> Option<Place> {
        to.filter(|side| side.id != shown.id).or(other.filter(|side| side.id != shown.id)).filter(|side| side.bank_account_id.is_some())
            // A transfer that arrives on another day is a row of its own and names only its account.
            .map(|side| self.place(side)).filter(|place| *place != self.place(shown) && (place.account_id != shown.bank_account_id.clone().unwrap_or_default() || !place.number_id.is_empty()))
    }

    /// Returns the bank account behind a side.
    fn account_of(&self, side: &JournalLine) -> Option<&'a model::BankAccount> {
        side.bank_account_id.as_ref().and_then(|id| self.book.account(id))
    }

    /// Returns the key of the built-in account behind a side.
    fn key_of(&self, side: &JournalLine) -> &'a str {
        self.ledgers.get(side.ledger_account_id.as_str()).map_or("", |ledger| ledger.key.as_str())
    }

    /// Describes the account and pocket of a side.
    fn place(&self, side: &JournalLine) -> Place {
        let Some(account) = self.account_of(side) else { return Place::default() };
        let number = side.bank_account_number_id.as_ref().and_then(|id| self.book.bank_account_numbers.iter().find(|number| number.id == *id));
        let has_pockets = self.pocket_counts.get(account.id.as_str()).is_some_and(|count| *count > 1);
        Place {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            number_id: number.map(|number| number.id.clone()).unwrap_or_default(),
            pocket: number.filter(|_| has_pockets).map(|number| number.label.clone()).unwrap_or_default(),
        }
    }
}
