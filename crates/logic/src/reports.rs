//! Module 7: what the family owns, how it grew, and where the money went.
//!
//! Every report only adds up journal lines. Nothing is stored, so a report can never be older
//! than the journal it shows.

use crate::completeness::build_coverage;
use crate::posting::UNTRACKED_KEY;
use model::{AccountKind, Book, Date, JournalEntry, JournalLine, LedgerAccount, Money};
use std::collections::{BTreeMap, HashMap};

/// Months that decide the usual monthly spending.
pub(crate) const RECENT_MONTHS: usize = 4;
/// Months over which one-off spending is spread, one whole year.
const NEED_MONTHS: usize = 12;
/// Groups shown under "what you own", in screen order.
const ASSET_GROUPS: [&str; 5] = ["bank_and_wallet", "investment", "valuables", UNTRACKED_KEY, "prepaid"];

/// One line of the journal with its entry and bookkeeping account.
pub(crate) struct Posting<'a> {
    /// The event.
    pub(crate) entry: &'a JournalEntry,
    /// The side.
    pub(crate) line: &'a JournalLine,
    /// The account it changes.
    pub(crate) ledger: &'a LedgerAccount,
    /// Key of the built-in account or group it belongs to.
    pub(crate) group: &'a str,
}

/// All journal lines of a book, ready to be added up. One member or the whole family.
pub struct Reports<'a> {
    /// The records.
    book: &'a Book,
    /// The lines in view.
    pub(crate) postings: Vec<Posting<'a>>,
}

/// An account inside a group of the asset report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetItem {
    /// Name of the bank account, or empty for money of the group itself.
    pub name: String,
    /// Owner.
    pub member_id: Option<String>,
    /// Balance.
    pub amount: Money,
    /// Last day a statement or typed balance speaks about, if any.
    pub known_until: Option<Date>,
    /// True when that day is more than a month before the report.
    pub is_outdated: bool,
}

/// One kind of asset or debt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetGroup {
    /// Key of the built-in account.
    pub key: String,
    /// Total.
    pub amount: Money,
    /// Accounts inside, largest first.
    pub items: Vec<AssetItem>,
}

/// Report 7.1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetSummary {
    /// Assets minus debts.
    pub net_worth: Money,
    /// Growth since the end of the month before.
    pub net_worth_change: Money,
    /// Everything owned.
    pub total_assets: Money,
    /// Everything owed.
    pub total_liabilities: Money,
    /// Part of the assets whose statement is missing.
    pub untracked_balance: Money,
    /// Kinds of assets.
    pub assets: Vec<AssetGroup>,
    /// Kinds of debts, as positive amounts.
    pub liabilities: Vec<AssetGroup>,
    /// Pockets marked as emergency fund.
    pub emergency_fund: Money,
    /// Usual spending of one month.
    pub monthly_need: Money,
    /// Net worth per member id. `None` holds what has no owner.
    pub by_member: Vec<(Option<String>, Money)>,
}

/// One month of report 7.2.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetWorthMonth {
    /// Month as `2026-12`.
    pub period: String,
    /// Income.
    pub income: Money,
    /// Expenses.
    pub expense: Money,
    /// Growth of investments and valuables.
    pub investment_gain: Money,
    /// Balances of accounts that were recorded for the first time.
    pub added_opening_balance: Money,
    /// Differences nobody has explained yet.
    pub unexplained: Money,
    /// Money received from minus money given to other members. Zero for the whole family.
    pub member_transfers: Money,
    /// Net worth on the last day.
    pub net_worth: Money,
}

impl NetWorthMonth {
    /// Returns income minus expenses.
    pub fn net_savings(&self) -> Money {
        self.income - self.expense
    }

    /// Returns the sum of all reasons why net worth changed.
    fn total_change(&self) -> Money {
        self.net_savings() + self.investment_gain + self.added_opening_balance + self.unexplained + self.member_transfers
    }
}

/// Report 7.2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetWorthChange {
    /// Net worth the day before the first month.
    pub opening_net_worth: Money,
    /// One row per month. Its net worth is the opening value plus all changes so far.
    pub months: Vec<NetWorthMonth>,
    /// All months added up. Its net worth is the closing value.
    pub total: NetWorthMonth,
}

/// One category with its amount per frequency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryAmount {
    /// Category id.
    pub ledger_account_id: String,
    /// Category name.
    pub name: String,
    /// Total.
    pub amount: Money,
    /// Part that comes back every month.
    pub monthly: Money,
}

/// Report 7.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomeExpense {
    /// Income per category, largest first.
    pub income: Vec<CategoryAmount>,
    /// Expenses per category, largest first.
    pub expense: Vec<CategoryAmount>,
    /// All income.
    pub total_income: Money,
    /// All expenses.
    pub total_expense: Money,
    /// Expenses that come back every month.
    pub monthly_expense: Money,
    /// Money that went to own accounts without a statement, net of what came back.
    pub untracked_total: Money,
}

/// One row of report 7.4.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashFlowItem {
    /// Name of the category or account.
    pub name: String,
    /// Key of built-in accounts, or empty.
    pub key: String,
    /// Plus is money in, minus is money out.
    pub amount: Money,
}

/// Report 7.4.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashFlow {
    /// Bank and wallets the day before.
    pub opening_cash: Money,
    /// Daily life: income, spending, card bills and untracked transfers.
    pub operating: Vec<CashFlowItem>,
    /// Buying and selling investments.
    pub investing: Vec<CashFlowItem>,
    /// Loans.
    pub financing: Vec<CashFlowItem>,
    /// Balances of accounts recorded for the first time.
    pub added_opening_balance: Money,
    /// Money received from minus money given to other members. Zero for the whole family.
    pub member_transfers: Money,
    /// Opening cash plus everything above.
    pub closing_cash: Money,
}

impl CashFlow {
    /// Adds up the rows of one part.
    pub fn sum(items: &[CashFlowItem]) -> Money {
        items.iter().map(|item| item.amount).sum()
    }
}

/// Result of one check that the reports fit together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerCheck {
    /// Stable code.
    pub code: &'static str,
    /// Account the check is about, or empty.
    pub label: String,
    /// How far the two numbers are apart. Zero means it fits.
    pub difference: Money,
}

impl<'a> Reports<'a> {
    /// Prepares the reports of the whole family or of one member.
    pub fn new(book: &'a Book, member_id: Option<&str>) -> Reports<'a> {
        let entries: HashMap<&str, &JournalEntry> = book.journal_entries.iter().map(|entry| (entry.id.as_str(), entry)).collect();
        let ledgers: HashMap<&str, &LedgerAccount> = book.ledger_accounts.iter().map(|ledger| (ledger.id.as_str(), ledger)).collect();
        let postings = book.journal_lines.iter().filter(|line| member_id.is_none() || line.member_id.as_deref() == member_id).filter_map(|line| {
            let ledger = *ledgers.get(line.ledger_account_id.as_str())?;
            let group = ledger.parent_id.as_ref().and_then(|id| ledgers.get(id.as_str())).unwrap_or(&ledger);
            Some(Posting { entry: entries.get(line.journal_entry_id.as_str())?, line, ledger, group: &group.key })
        }).collect();
        Reports { book, postings }
    }

    /// Returns the last day a report should look at by default. (FSD 3.7)
    ///
    /// Rules: the end of the newest month in which every required account is complete, else the
    /// end of the month with the newest row.
    pub fn default_end(book: &Book) -> Option<Date> {
        let complete = build_coverage(book).last_complete_month;
        complete.or_else(|| book.statement_lines.iter().map(|line| line.date).max()).map(Date::last_of_month)
    }

    /// Lists the months that have entries, oldest first. The month of opening balances is left out.
    pub fn list_months(book: &Book) -> Vec<Date> {
        let Some(first) = book.statement_lines.iter().map(|line| line.date.first_of_month()).min() else { return Vec::new() };
        let last = book.statement_lines.iter().map(|line| line.date.first_of_month()).max().unwrap_or(first);
        months_between(first, last)
    }

    /// Builds the overview of everything owned and owed on a day. (FSD 7.1)
    pub fn build_asset_summary(&self, day: Date) -> AssetSummary {
        let assets: Vec<AssetGroup> = ASSET_GROUPS.iter().map(|key| self.build_group(key, day, 1)).filter(|group| group.amount != Money::ZERO || !group.items.is_empty()).collect();
        let mut debt_keys: Vec<&str> = self.postings.iter().filter(|posting| posting.ledger.account_type == "liability").map(|posting| posting.group).collect();
        debt_keys.sort_unstable();
        debt_keys.dedup();
        let liabilities: Vec<AssetGroup> = debt_keys.iter().map(|key| self.build_group(key, day, -1)).filter(|group| group.amount != Money::ZERO).collect();
        let emergency_ids: Vec<&String> = self.book.bank_account_numbers.iter().filter(|number| number.is_emergency_fund).map(|number| &number.id).collect();
        let emergency_fund = self.sum_until(day, |posting| posting.ledger.account_type == "asset" && posting.line.bank_account_number_id.as_ref().is_some_and(|id| emergency_ids.contains(&id)));
        let mut by_member: BTreeMap<Option<String>, Money> = BTreeMap::new();
        for posting in self.postings.iter().filter(|posting| is_balance(posting) && posting.entry.entry_date <= day) {
            *by_member.entry(posting.line.member_id.clone()).or_default() += posting.line.change();
        }
        let mut by_member: Vec<(Option<String>, Money)> = by_member.into_iter().filter(|(_, amount)| *amount != Money::ZERO).collect();
        by_member.sort_by_key(|(_, amount)| -*amount);
        let net_worth = self.net_worth(day);
        AssetSummary {
            net_worth,
            net_worth_change: net_worth - self.net_worth(day.first_of_month().previous_day()),
            total_assets: self.sum_until(day, |posting| posting.ledger.account_type == "asset"),
            total_liabilities: -self.sum_until(day, |posting| posting.ledger.account_type == "liability"),
            untracked_balance: self.sum_until(day, |posting| posting.group == UNTRACKED_KEY),
            assets,
            liabilities,
            emergency_fund,
            monthly_need: self.monthly_need(day),
            by_member,
        }
    }

    /// Explains month by month why net worth changed. (FSD 7.2)
    ///
    /// Rules: every number comes from a movement, and net worth is the opening value plus those
    /// movements. [`Reports::run_checks`] compares the result with report 7.1.
    pub fn build_net_worth_change(&self, from: Date, to: Date) -> NetWorthChange {
        let opening_net_worth = self.net_worth(from.first_of_month().previous_day());
        let mut net_worth = opening_net_worth;
        let mut total = NetWorthMonth { period: String::new(), ..NetWorthMonth::default() };
        let months = months_between(from.first_of_month(), to.first_of_month()).into_iter().map(|month| {
            let row = self.build_month(month, to);
            net_worth += row.total_change();
            total.income += row.income;
            total.expense += row.expense;
            total.investment_gain += row.investment_gain;
            total.added_opening_balance += row.added_opening_balance;
            total.unexplained += row.unexplained;
            total.member_transfers += row.member_transfers;
            NetWorthMonth { net_worth, ..row }
        }).collect();
        total.net_worth = net_worth;
        NetWorthChange { opening_net_worth, months, total }
    }

    /// Adds up income and expenses by the month they belong to. (FSD 7.3)
    pub fn build_income_expense(&self, from: Date, to: Date) -> IncomeExpense {
        let (first, last) = (from.period(), to.period());
        let is_in = |posting: &&Posting<'_>| posting.entry.period >= first && posting.entry.period <= last;
        let collect = |account_type: &str, sign: i64| {
            let mut rows: BTreeMap<&str, CategoryAmount> = BTreeMap::new();
            for posting in self.postings.iter().filter(is_in).filter(|posting| posting.ledger.account_type == account_type) {
                let row = rows.entry(&posting.ledger.id).or_insert_with(|| CategoryAmount {
                    ledger_account_id: posting.ledger.id.clone(), name: posting.ledger.name.clone(), amount: Money::ZERO, monthly: Money::ZERO,
                });
                let amount = Money(posting.line.change().0 * sign);
                row.amount += amount;
                if posting.entry.frequency == "monthly" {
                    row.monthly += amount;
                }
            }
            let mut rows: Vec<CategoryAmount> = rows.into_values().filter(|row| row.amount != Money::ZERO || row.monthly != Money::ZERO).collect();
            rows.sort_by_key(|row| -row.amount);
            rows
        };
        let (income, expense) = (collect("income", -1), collect("expense", 1));
        let day_before = from.first_of_month().previous_day();
        let is_untracked = |posting: &Posting<'_>| posting.group == UNTRACKED_KEY;
        IncomeExpense {
            total_income: income.iter().map(|row| row.amount).sum(),
            total_expense: expense.iter().map(|row| row.amount).sum(),
            monthly_expense: expense.iter().map(|row| row.monthly).sum(),
            untracked_total: self.sum_until(to, is_untracked) - self.sum_until(day_before, is_untracked),
            income,
            expense,
        }
    }

    /// Follows the cash of banks and wallets. (FSD 7.4)
    ///
    /// Rules: only entries that change the total cash count, so transfers between own banks
    /// disappear. What stands against the cash in the entry says where it went. Credit card
    /// purchases therefore show up when the bill is paid.
    pub fn build_cash_flow(&self, from: Date, to: Date) -> CashFlow {
        let start = from.first_of_month();
        let cash_ledgers = self.cash_ledger_ids();
        let is_cash = |posting: &Posting<'_>| cash_ledgers.contains(&posting.ledger.id.as_str());
        let opening_cash = self.sum_until(start.previous_day(), is_cash);
        let mut entries: BTreeMap<&str, Vec<&Posting<'_>>> = BTreeMap::new();
        for posting in self.postings.iter().filter(|posting| posting.entry.entry_date >= start && posting.entry.entry_date <= to) {
            entries.entry(&posting.entry.id).or_default().push(posting);
        }
        let mut parts: BTreeMap<(&str, &str), CashFlowItem> = BTreeMap::new();
        let (mut added_opening_balance, mut member_transfers) = (Money::ZERO, Money::ZERO);
        for postings in entries.into_values().filter(|postings| postings.iter().any(|posting| is_cash(posting))) {
            // For one member an entry may be only half in view. The rest came from another member.
            member_transfers += postings.iter().map(|posting| posting.line.change()).sum();
            for posting in postings.into_iter().filter(|posting| !is_cash(posting)) {
                let amount = -posting.line.change();
                if posting.group == "opening_balance" {
                    added_opening_balance += amount;
                    continue;
                }
                let activity = match posting.ledger.cash_flow_activity.as_str() {
                    "investing" => "investing",
                    "financing" => "financing",
                    _ => "operating",
                };
                // Untracked transfers are one row, however many accounts they went to.
                let item = parts.entry((activity, posting.ledger.id.as_str())).or_insert_with(|| CashFlowItem { name: posting.ledger.name.clone(), key: posting.ledger.key.clone(), amount: Money::ZERO });
                item.amount += amount;
            }
        }
        let mut lists: HashMap<&str, Vec<CashFlowItem>> = HashMap::new();
        for ((activity, _), item) in parts {
            if item.amount != Money::ZERO {
                lists.entry(activity).or_default().push(item);
            }
        }
        let mut take = |activity: &str| {
            let mut items = lists.remove(activity).unwrap_or_default();
            items.sort_by_key(|item| -item.amount);
            items
        };
        let (operating, investing, financing) = (take("operating"), take("investing"), take("financing"));
        let closing_cash = opening_cash + CashFlow::sum(&operating) + CashFlow::sum(&investing) + CashFlow::sum(&financing) + added_opening_balance + member_transfers;
        CashFlow { opening_cash, operating, investing, financing, added_opening_balance, member_transfers, closing_cash }
    }

    /// Checks that the reports of a period fit together and fit the statements. (FSD 7.5, `run_ledger_checks`)
    ///
    /// Returns only the checks that failed.
    pub fn run_checks(&self, from: Date, to: Date) -> Vec<LedgerCheck> {
        let mut checks = vec![
            LedgerCheck { code: "unbalanced_entry", label: String::new(), difference: largest_imbalance(self.book) },
            LedgerCheck { code: "net_worth", label: String::new(), difference: self.net_worth(to) - self.build_net_worth_change(from, to).total.net_worth },
        ];
        let cash_ledgers = self.cash_ledger_ids();
        let cash = self.sum_until(to, |posting| cash_ledgers.contains(&posting.ledger.id.as_str()));
        checks.push(LedgerCheck { code: "closing_cash", label: String::new(), difference: cash - self.build_cash_flow(from, to).closing_cash });
        checks.extend(self.check_statement_balances(to));
        checks.retain(|check| check.difference != Money::ZERO);
        checks
    }

    /// Compares each pocket with the newest printed closing balance up to a day.
    fn check_statement_balances(&self, to: Date) -> Vec<LedgerCheck> {
        self.book.bank_account_numbers.iter().filter_map(|number| {
            let account = self.book.account(&number.bank_account_id)?;
            let newest = self.book.statement_balances.iter().filter(|balance| balance.bank_account_number_id == number.id && balance.period_end <= to && balance.closing_balance.is_some())
                .max_by_key(|balance| (balance.period_end, balance.period_start))?;
            let of_number = |posting: &Posting<'_>| posting.ledger.id == account.ledger_account_id && posting.line.bank_account_number_id.as_ref() == Some(&number.id);
            if !self.postings.iter().any(of_number) {
                return None;
            }
            let difference = newest.closing_balance? - self.sum_until(newest.period_end, of_number);
            let label = if account.name.contains(&number.label) { account.name.clone() } else { format!("{} {}", account.name, number.label) };
            Some(LedgerCheck { code: "statement_balance", label, difference })
        }).collect()
    }

    /// Builds one month of report 7.2 from movements, up to a day.
    fn build_month(&self, month: Date, to: Date) -> NetWorthMonth {
        let end = month.last_of_month().min(to);
        let mut row = NetWorthMonth { period: month.period(), ..NetWorthMonth::default() };
        for posting in self.postings.iter().filter(|posting| posting.entry.entry_date >= month && posting.entry.entry_date <= end) {
            let change = posting.line.change();
            // Within the family every entry adds up to zero. What is left for one member came from another.
            row.member_transfers += change;
            match (posting.ledger.account_type.as_str(), posting.group) {
                ("income", _) => row.income += -change,
                ("expense", _) => row.expense += change,
                ("net_worth", "investment_gain") => row.investment_gain += -change,
                ("net_worth", "opening_balance") => row.added_opening_balance += -change,
                ("net_worth", _) => row.unexplained += -change,
                _ => {}
            }
        }
        row
    }

    /// Computes what one normal month costs. (FSD 8.1, `monthly_need`)
    ///
    /// Rules: average of the recurring spending of the last months, plus one-off spending and
    /// untracked transfers spread over the last year, or over all months while there are fewer.
    pub(crate) fn monthly_need(&self, day: Date) -> Money {
        let months = self.need_months(day);
        if months.is_empty() {
            return Money::ZERO;
        }
        let all = self.build_income_expense(months[0], day);
        let recent = &months[months.len().saturating_sub(RECENT_MONTHS)..];
        let usual = self.build_income_expense(recent[0], day).monthly_expense;
        let occasional = all.total_expense - all.monthly_expense + all.untracked_total.max(Money::ZERO);
        Money(usual.0 / recent.len() as i64 + occasional.0 / months.len() as i64)
    }

    /// Lists the months behind [`Reports::monthly_need`], oldest first.
    pub(crate) fn need_months(&self, day: Date) -> Vec<Date> {
        let Some(first) = Reports::list_months(self.book).first().copied() else { return Vec::new() };
        let mut months = months_between(first, day.first_of_month());
        months.drain(..months.len().saturating_sub(NEED_MONTHS));
        months
    }

    /// Collects the accounts of one group. The sign turns debts into positive amounts.
    fn build_group(&self, key: &str, day: Date, sign: i64) -> AssetGroup {
        let mut items: BTreeMap<Option<&str>, AssetItem> = BTreeMap::new();
        for posting in self.postings.iter().filter(|posting| posting.group == key && posting.entry.entry_date <= day) {
            let item = items.entry(posting.line.bank_account_id.as_deref()).or_insert_with(|| self.start_item(posting, day));
            item.amount += Money(posting.line.change().0 * sign);
        }
        let mut items: Vec<AssetItem> = items.into_values().filter(|item| item.amount != Money::ZERO).collect();
        items.sort_by_key(|item| -item.amount);
        AssetGroup { key: key.to_string(), amount: items.iter().map(|item| item.amount).sum(), items }
    }

    /// Starts an account of a group with its name and the age of its balance.
    fn start_item(&self, posting: &Posting<'_>, day: Date) -> AssetItem {
        let account = posting.line.bank_account_id.as_ref().and_then(|id| self.book.account(id));
        let known_until = account.and_then(|account| {
            let numbers: Vec<&String> = self.book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id).map(|number| &number.id).collect();
            let printed = self.book.statement_balances.iter().filter(|balance| numbers.contains(&&balance.bank_account_number_id)).map(|balance| balance.period_end);
            let typed = self.book.balance_snapshots.iter().filter(|snapshot| snapshot.bank_account_id == account.id).map(|snapshot| snapshot.snapshot_date);
            printed.chain(typed).max()
        });
        AssetItem {
            name: account.map(|account| account.name.clone()).unwrap_or_default(),
            member_id: posting.line.member_id.clone(),
            amount: Money::ZERO,
            known_until,
            is_outdated: account.is_some() && posting.group != UNTRACKED_KEY && known_until.is_none_or(|until| until < day.previous_month()),
        }
    }

    /// Returns assets minus debts on a day.
    fn net_worth(&self, day: Date) -> Money {
        self.sum_until(day, is_balance)
    }

    /// Adds up all chosen lines up to and including a day.
    pub(crate) fn sum_until(&self, day: Date, is_wanted: impl Fn(&Posting<'a>) -> bool) -> Money {
        self.postings.iter().filter(|posting| posting.entry.entry_date <= day && is_wanted(posting)).map(|posting| posting.line.change()).sum()
    }

    /// Lists the bookkeeping accounts of banks and wallets.
    fn cash_ledger_ids(&self) -> Vec<&'a str> {
        self.book.bank_accounts.iter().filter(|account| matches!(account.kind, AccountKind::Bank | AccountKind::EWallet)).map(|account| account.ledger_account_id.as_str()).collect()
    }
}

/// Tells whether a line changes what the family owns or owes.
fn is_balance(posting: &Posting<'_>) -> bool {
    matches!(posting.ledger.account_type.as_str(), "asset" | "liability")
}

/// Returns the largest difference between debit and credit inside one entry.
fn largest_imbalance(book: &Book) -> Money {
    let mut sums: HashMap<&str, Money> = HashMap::new();
    for line in &book.journal_lines {
        *sums.entry(&line.journal_entry_id).or_default() += line.change();
    }
    sums.into_values().map(Money::abs).max().unwrap_or_default()
}

/// Lists the first days of all months from one to another.
pub(crate) fn months_between(first: Date, last: Date) -> Vec<Date> {
    let mut months = Vec::new();
    let mut month = first;
    while month <= last {
        months.push(month);
        month = month.first_of_next_month();
    }
    months
}

/// Lists investment accounts whose transactions no bank row paid for, with their number of rows.
///
/// Why: purchases are counted from the paying account. Without it the investment would be
/// missing from the assets without a word.
pub fn list_unpaid_investments(book: &Book) -> Vec<(String, usize)> {
    book.bank_accounts.iter().filter(|account| account.kind == model::AccountKind::Investment)
        .filter(|account| !book.journal_lines.iter().any(|line| line.ledger_account_id == account.ledger_account_id))
        .map(|account| (account.id.clone(), book.statement_lines.iter().filter(|line| line.bank_account_id == account.id).count()))
        .filter(|(_, count)| *count > 0).collect()
}
