//! Module 8: the family's habits in a few numbers, and what could change.
//!
//! Every number comes from the reports of module 7 or from the same journal lines, so the
//! dashboard can never tell another story than the reports.

use crate::AppError;
use crate::completeness::build_coverage;
use crate::files::add_audit_log;
use crate::insights::{Insight, OutlookFacts, Pillar, Projection, SpendingShare, build_pillars, build_projection, build_shares, list_insights};
use crate::money_flow::{MoneyFlow, build_money_flow};
use crate::ports::System;
use crate::posting::UNTRACKED_KEY;
use crate::reports::{AssetSummary, NetWorthChange, RECENT_MONTHS, Reports, months_between};
use model::{Book, Budget, Date, LedgerAccount, Money};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Months that decide the average behind a saving idea.
const SAVING_MONTHS: usize = 5;
/// Thriftiest months whose average becomes the automatic target.
const THRIFTY_MONTHS: usize = 3;
/// Fewest months with spending before an automatic target means anything.
const MIN_TARGET_MONTHS: usize = 4;
/// Fewest months before "earlier" and "lately" can be compared.
const MIN_TREND_MONTHS: usize = 5;
/// Tenths in one, for ratios with one decimal.
const TENTHS: i64 = 10;
/// Key of the salary category.
const SALARY_KEY: &str = "salary";
/// Key of the category for spending without a known purpose.
const UNSPECIFIED_KEY: &str = "unspecified";
/// Key of the group whose target only the user can choose, because subscriptions cost the same every month.
const FIXED_PRICE_GROUP: &str = "subscriptions";
/// Groups behind the measure for food.
const FOOD_GROUPS: [&str; 2] = ["groceries", "dining"];
/// Members shown one by one when the setting is missing.
const DEFAULT_MAX_MEMBERS: u64 = 4;
/// Kinds of [`Budget`].
pub const BUDGET_KINDS: [&str; 2] = ["limit", "saving_target"];

/// One income or expense line of the journal.
struct Flow<'a> {
    /// Month it belongs to.
    period: &'a str,
    /// Category.
    ledger: &'a LedgerAccount,
    /// Owner.
    member_id: Option<&'a str>,
    /// Whether it comes back every month.
    is_monthly: bool,
    /// Always positive for normal income and normal spending.
    amount: Money,
}

/// Income and spending of one month.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DashboardMonth {
    /// Month as `2026-12`.
    pub period: String,
    /// Salary up to the known salary.
    pub regular_income: Money,
    /// All other income.
    pub extra_income: Money,
    /// Spending that comes back every month.
    pub monthly_expense: Money,
    /// One-off spending.
    pub occasional_expense: Money,
    /// Money that went to own accounts without a statement, minus what came back.
    pub untracked: Money,
    /// False while a required statement is missing.
    pub is_complete: bool,
}

/// Something large that explains an unusual month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthEvent {
    /// Month.
    pub period: String,
    /// True for extra income, false for one-off spending.
    pub is_income: bool,
    /// All extra income or all one-off spending of the month.
    pub amount: Money,
    /// Largest category behind it. `None` when it was extra money on top of the salary.
    pub category_name: Option<String>,
    /// What the user wrote about it. (FSD 9.1)
    pub note: Option<String>,
}

/// Income of one member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberIncome {
    /// Member, or nobody.
    pub member_id: Option<String>,
    /// True when it stands for everybody who is not listed one by one.
    pub is_rest: bool,
    /// Salary up to the known salary.
    pub regular: Money,
    /// All other income.
    pub extra: Money,
}

/// Categories that are shown as one line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpendingGroup {
    /// Key of the group.
    pub key: String,
    /// Id and name of its categories. With one, its name is the name of the group.
    pub categories: Vec<(String, String)>,
}

/// A group with what it costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCost {
    /// The group.
    pub group: SpendingGroup,
    /// Average per month, or a total where noted.
    pub amount: Money,
    /// Spending of the last month.
    pub last_month: Money,
    /// Months in which something was spent.
    pub month_count: usize,
    /// Limit of the user.
    pub limit: Option<Money>,
}

impl GroupCost {
    /// Returns how far the last month went over the limit, if it did.
    pub fn over_limit(&self) -> Option<Money> {
        self.limit.map(|limit| self.last_month - limit).filter(|over| *over > Money::ZERO)
    }
}

/// What one normal month costs. (FSD 8.1)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthlyNeed {
    /// Same number as in the asset report.
    pub total: Money,
    /// Spending that comes back every month, average of the last months.
    pub monthly: Money,
    /// One-off spending spread over the year.
    pub occasional: Money,
    /// Untracked transfers spread over the year.
    pub untracked: Money,
    /// Months behind `monthly`.
    pub recent_months: Vec<String>,
    /// Months behind `occasional` and `untracked`.
    pub year_months: Vec<String>,
    /// Groups behind `monthly`, largest first.
    pub monthly_groups: Vec<GroupCost>,
    /// Groups behind `occasional`, largest first.
    pub occasional_groups: Vec<GroupCost>,
}

/// A group that could cost less. (FSD 8.2, `saving_potential`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavingIdea {
    /// The group.
    pub group: SpendingGroup,
    /// Spending per month, in the order of [`MonthlyNeed::year_months`].
    pub months: Vec<Money>,
    /// Average of the last months.
    pub average: Money,
    /// What the user or the thriftiest months say it should cost.
    pub target: Option<Money>,
    /// True when the user chose the target.
    pub is_own_target: bool,
    /// Average minus target, never below zero.
    pub potential: Money,
}

/// How spending in a group changed. (FSD 8.2, `expense_change`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupChange {
    /// The group.
    pub group: SpendingGroup,
    /// Average per month before the last months.
    pub before: Money,
    /// Average per month lately.
    pub after: Money,
}

/// How the numbers of a [`HealthMetric`] are meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricUnit {
    /// Tenths of a percent.
    Percent,
    /// Tenths of a month.
    Months,
    /// Money per month.
    Money,
}

/// One measure of financial health. (FSD 8.2, `health_metrics`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthMetric {
    /// Stable code.
    pub code: &'static str,
    /// Current value, or nothing when it cannot be judged.
    pub value: Option<i64>,
    /// Target from the settings or from the saving targets.
    pub target: Option<i64>,
    /// What the two numbers are.
    pub unit: MetricUnit,
    /// Whether the value reaches the target.
    pub is_good: Option<bool>,
}

/// Everything the pages of the dashboard show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dashboard {
    /// Months of the period.
    pub months: Vec<DashboardMonth>,
    /// Large one-off events.
    pub events: Vec<MonthEvent>,
    /// Income per member, largest first.
    pub income_by_member: Vec<MemberIncome>,
    /// All income of the period.
    pub total_income: Money,
    /// All spending of the period.
    pub total_expense: Money,
    /// Untracked transfers of the period.
    pub total_untracked: Money,
    /// Assets minus debts at the end.
    pub net_worth: Money,
    /// Growth during the period.
    pub net_worth_change: Money,
    /// What one normal month costs.
    pub need: MonthlyNeed,
    /// Totals of the period that can be reduced.
    pub reducible: Vec<GroupCost>,
    /// Totals of the period that are hard to reduce.
    pub fixed: Vec<GroupCost>,
    /// Totals of the period whose purpose is unclear.
    pub unclear: Vec<GroupCost>,
    /// Groups that could cost less, largest potential first.
    pub ideas: Vec<SavingIdea>,
    /// Changes per group, largest rise first. Empty with too few months.
    pub changes: Vec<GroupChange>,
    /// Months compared with [`MonthlyNeed::recent_months`].
    pub earlier_months: Vec<String>,
    /// Measures with their targets. The four of the overview come first.
    pub metrics: Vec<HealthMetric>,
    /// What is owned and owed at the end. (FSD 7.1)
    pub summary: AssetSummary,
    /// How that grew month by month. (FSD 7.2)
    pub change: NetWorthChange,
    /// Who paid whom.
    pub flow: MoneyFlow,
    /// Purposes of the income.
    pub shares: Vec<SpendingShare>,
    /// Verdict per pillar of financial health.
    pub pillars: Vec<Pillar>,
    /// Where today's habits lead.
    pub projection: Projection,
    /// Lessons from the numbers, the most important ones first.
    pub insights: Vec<Insight>,
}

/// Builds the dashboard for the whole family or one member. (FSD 8.1, `build_dashboard`)
///
/// Rules: income and spending count in the month they belong to, as in report 7.3. Limits and
/// targets are set for the family, so they are left out for a single member.
pub fn build_dashboard(book: &Book, member_id: Option<&str>, from: Date, to: Date) -> Dashboard {
    let reports = Reports::new(book, member_id);
    let flows = list_flows(&reports);
    let groups = list_spending_groups(book);
    let budget = |group: &str, kind: &str| if member_id.is_some() { None } else { find_budget(book, group, kind) };
    let periods: Vec<String> = months_between(from.first_of_month(), to).iter().map(|month| month.period()).collect();
    let regular = split_regular_income(book, &flows);
    let months = build_months(book, &reports, &flows, &regular, from, to);
    let (change, summary) = (reports.build_net_worth_change(from, to), reports.build_asset_summary(to));
    let need = build_need(&reports, &flows, &groups, to, &budget);

    let totals = |is_wanted: &dyn Fn(&LedgerAccount) -> bool| {
        let chosen: Vec<&Flow<'_>> = flows.iter().filter(|flow| is_wanted(flow.ledger)).collect();
        cost_groups(&groups, &chosen, &periods, 1, &|_| None)
    };
    let is_unclear = |ledger: &LedgerAccount| ledger.spending_group == "unclear";
    let recent = need.recent_months.len();
    let earlier_months: Vec<String> = if need.year_months.len() < MIN_TREND_MONTHS { Vec::new() } else { need.year_months[..need.year_months.len() - recent].to_vec() };
    let (total_income, total_expense) = (months.iter().map(|month| month.regular_income + month.extra_income).sum(), months.iter().map(|month| month.monthly_expense + month.occasional_expense).sum());
    let total_untracked = months.iter().map(|month| month.untracked).sum();
    let unspecified = flows.iter().filter(|flow| flow.ledger.key == UNSPECIFIED_KEY && periods.iter().any(|period| period == flow.period)).map(|flow| flow.amount).sum();
    let recent_salary: Money = regular.iter().filter(|(key, _)| need.recent_months.contains(&key.0)).map(|(_, amount)| *amount).sum();
    let ideas = list_ideas(&groups, &flows, &need, &budget);
    let metrics = build_metrics(book, &need, &ideas, &MetricFacts { total_income, total_expense, total_untracked, unspecified, salary: Money(recent_salary.0 / recent.max(1) as i64), emergency_fund: summary.emergency_fund });
    let purpose = |name: &str| flows.iter().filter(|flow| flow.ledger.account_type == "expense" && flow.ledger.spending_group == name && periods.iter().any(|period| period == flow.period)).map(|flow| flow.amount).sum::<Money>();
    let (needs, wants, social) = (purpose("need"), purpose("want"), purpose("social"));
    let facts = OutlookFacts {
        // Categories of the user without a purpose are unclear, too.
        by_purpose: [needs, wants, social, total_expense - needs - wants - social],
        salary: find_current_salary(book, &regular, &need.recent_months, member_id, &to.first_of_next_month().period()),
        emergency_months: book.setting_number("emergency_fund_months", 0) as i64,
    };
    let mut page = Dashboard {
        events: list_events(book, &flows, &regular, &months),
        income_by_member: join_rest(list_member_income(&flows, &regular, &periods), book.setting_number("max_dashboard_members", DEFAULT_MAX_MEMBERS) as usize),
        total_income,
        total_expense,
        total_untracked,
        net_worth: summary.net_worth,
        net_worth_change: summary.net_worth - change.opening_net_worth,
        reducible: totals(&|ledger| ledger.is_reducible && !is_unclear(ledger)),
        fixed: totals(&|ledger| !ledger.is_reducible && !is_unclear(ledger)),
        unclear: totals(&is_unclear),
        flow: build_money_flow(book, &reports, &periods),
        ideas,
        changes: list_changes(&groups, &flows, &need, &earlier_months),
        earlier_months,
        metrics,
        months,
        need,
        summary,
        change,
        shares: Vec::new(),
        pillars: Vec::new(),
        projection: Projection::default(),
        insights: Vec::new(),
    };
    page.shares = build_shares(&page, &facts);
    page.projection = build_projection(&page, &facts);
    page.pillars = build_pillars(&page, &page.projection);
    page.insights = list_insights(&page, &page.projection);
    page
}

/// Finds the regular income of the month to come.
///
/// Rules: the typed salary of a member that applies then counts, so a raise that is already known is
/// not missed. Without one, the average of the last months.
fn find_current_salary(book: &Book, regular: &RegularIncome, recent_months: &[String], member_id: Option<&str>, next_month: &str) -> Money {
    if recent_months.is_empty() {
        return Money::ZERO;
    }
    let typed = book.recurring_incomes.iter().map(|income| income.member_id.clone()).filter(|id| member_id.is_none() || id.as_deref() == member_id);
    let earners: BTreeSet<Option<String>> = regular.keys().map(|(_, id)| id.clone()).chain(typed).collect();
    earners.iter().map(|id| {
        let known = find_known_salary(book, id, next_month);
        let earned: Money = regular.iter().filter(|(key, _)| key.1 == *id && recent_months.contains(&key.0)).map(|(_, amount)| *amount).sum();
        if known > Money::ZERO { known } else { Money(earned.0 / recent_months.len() as i64) }
    }).sum()
}

/// Joins the members with the least income when there are more than a chart can show. (FSD 8.1)
fn join_rest(mut rows: Vec<MemberIncome>, max_count: usize) -> Vec<MemberIncome> {
    if rows.len() > max_count.max(2) {
        let rest = rows.split_off(max_count.max(2) - 1);
        rows.push(MemberIncome { member_id: None, is_rest: true, regular: rest.iter().map(|row| row.regular).sum(), extra: rest.iter().map(|row| row.extra).sum() });
    }
    rows
}

/// Lists the groups of all expense categories.
pub fn list_spending_groups(book: &Book) -> Vec<SpendingGroup> {
    let mut groups: Vec<SpendingGroup> = Vec::new();
    for ledger in crate::categories::list_categories(book).into_iter().filter(|ledger| ledger.account_type == "expense") {
        let position = groups.iter().position(|group| group.key == group_key(ledger)).unwrap_or_else(|| {
            groups.push(SpendingGroup { key: group_key(ledger).to_string(), categories: Vec::new() });
            groups.len() - 1
        });
        groups[position].categories.push((ledger.id.clone(), ledger.name.clone()));
    }
    groups
}

/// Sets or removes a monthly limit or saving target. (FSD 9.2, `save_budget`)
///
/// # Errors
/// Refuses unknown groups and kinds, and amounts that are not above zero.
pub fn save_budget(book: &mut Book, system: &dyn System, report_group: &str, kind: &str, amount: Option<Money>) -> Result<(), AppError> {
    if !BUDGET_KINDS.contains(&kind) || !list_spending_groups(book).iter().any(|group| group.key == report_group) {
        return Err(AppError::new("category_not_found"));
    }
    if amount.is_some_and(|amount| amount <= Money::ZERO) {
        return Err(AppError::new("unreadable_amount"));
    }
    book.budgets.retain(|budget| budget.report_group != report_group || budget.kind != kind);
    if let Some(amount) = amount {
        book.budgets.push(Budget { id: system.new_id(), report_group: report_group.to_string(), kind: kind.to_string(), amount });
    }
    add_audit_log(book, system, "budget_saved", &format!("{report_group} {kind}"));
    Ok(())
}

/// Removes limits of groups that lost their last category.
pub(crate) fn drop_orphaned_budgets(book: &mut Book) {
    let keys: BTreeSet<String> = list_spending_groups(book).into_iter().map(|group| group.key).collect();
    book.budgets.retain(|budget| keys.contains(&budget.report_group));
}

/// Finds a limit or target.
fn find_budget(book: &Book, group: &str, kind: &str) -> Option<Money> {
    book.budgets.iter().find(|budget| budget.report_group == group && budget.kind == kind).map(|budget| budget.amount)
}

/// Returns the group of a category. One without a group stands for itself.
pub(crate) fn group_key(ledger: &LedgerAccount) -> &str {
    if ledger.report_group.is_empty() { &ledger.id } else { &ledger.report_group }
}

/// Collects income and spending as positive amounts.
fn list_flows<'a>(reports: &'a Reports<'a>) -> Vec<Flow<'a>> {
    reports.postings.iter().filter_map(|posting| {
        let sign = match posting.ledger.account_type.as_str() {
            "income" => -1,
            "expense" => 1,
            _ => return None,
        };
        Some(Flow {
            period: &posting.entry.period, ledger: posting.ledger, member_id: posting.line.member_id.as_deref(), is_monthly: posting.entry.frequency == "monthly", amount: Money(posting.line.change().0 * sign),
        })
    }).collect()
}

/// Regular income by month and member.
type RegularIncome = BTreeMap<(String, Option<String>), Money>;

/// Finds how much of each month's salary is the normal salary. (FSD 8.1, `regular_income`)
///
/// Rules: a salary above the known salary is regular only up to that amount. Without a known
/// salary all of it is regular.
fn split_regular_income(book: &Book, flows: &[Flow<'_>]) -> RegularIncome {
    let mut salaries: RegularIncome = BTreeMap::new();
    for flow in flows.iter().filter(|flow| is_salary(book, flow)) {
        *salaries.entry((flow.period.to_string(), flow.member_id.map(str::to_string))).or_default() += flow.amount;
    }
    for ((period, member_id), amount) in &mut salaries {
        let known = find_known_salary(book, member_id, period);
        *amount = (if known > Money::ZERO { (*amount).min(known) } else { *amount }).max(Money::ZERO);
    }
    salaries
}

/// Tells whether an income line is a salary: by its category, or by the category of a typed salary.
fn is_salary(book: &Book, flow: &Flow<'_>) -> bool {
    flow.ledger.account_type == "income" && (flow.ledger.key == SALARY_KEY || book.recurring_incomes.iter().any(|income| income.ledger_account_id == flow.ledger.id && income.member_id.as_deref() == flow.member_id))
}

/// Adds up the newest typed salary of each account of a member in a month.
fn find_known_salary(book: &Book, member_id: &Option<String>, period: &str) -> Money {
    let mut newest: HashMap<(&str, &str), (Date, Money)> = HashMap::new();
    for income in book.recurring_incomes.iter().filter(|income| income.member_id == *member_id && income.effective_from.period().as_str() <= period) {
        let entry = newest.entry((&income.bank_account_id, &income.ledger_account_id)).or_insert((income.effective_from, income.amount));
        if income.effective_from >= entry.0 {
            *entry = (income.effective_from, income.amount);
        }
    }
    newest.into_values().map(|(_, amount)| amount).sum()
}

/// Adds up income and spending month by month.
fn build_months(book: &Book, reports: &Reports<'_>, flows: &[Flow<'_>], regular: &RegularIncome, from: Date, to: Date) -> Vec<DashboardMonth> {
    let coverage = build_coverage(book);
    let is_untracked = |posting: &crate::reports::Posting<'_>| posting.group == UNTRACKED_KEY;
    months_between(from.first_of_month(), to).into_iter().map(|month| {
        let period = month.period();
        let sum = |is_wanted: &dyn Fn(&&Flow<'_>) -> bool| flows.iter().filter(|flow| flow.period == period).filter(is_wanted).map(|flow| flow.amount).sum::<Money>();
        let income = sum(&|flow| flow.ledger.account_type == "income");
        let regular_income = regular.iter().filter(|(key, _)| key.0 == period).map(|(_, amount)| *amount).sum();
        DashboardMonth {
            regular_income,
            extra_income: income - regular_income,
            monthly_expense: sum(&|flow| flow.ledger.account_type == "expense" && flow.is_monthly),
            occasional_expense: sum(&|flow| flow.ledger.account_type == "expense" && !flow.is_monthly),
            untracked: reports.sum_until(month.last_of_month().min(to), is_untracked) - reports.sum_until(month.previous_day(), is_untracked),
            is_complete: coverage.is_complete(book, month),
            period,
        }
    }).collect()
}

/// Explains months with large extra income or one-off spending. (FSD 8.2, `event_note`)
fn list_events(book: &Book, flows: &[Flow<'_>], regular: &RegularIncome, months: &[DashboardMonth]) -> Vec<MonthEvent> {
    let min_amount = Money(book.setting_number("event_note_min_amount", u64::MAX >> 1) as i64);
    let mut events = Vec::new();
    for month in months {
        for (is_income, amount) in [(true, month.extra_income), (false, month.occasional_expense)] {
            let kind = if is_income { "income" } else { "expense" };
            let note = book.period_notes.iter().find(|note| note.period == month.period && note.kind == kind).map(|note| note.note.clone());
            if amount < min_amount && note.is_none() {
                continue;
            }
            let mut names: HashMap<&str, Money> = HashMap::new();
            let is_wanted = |flow: &&Flow<'_>| flow.period == month.period && if is_income { flow.ledger.account_type == "income" && !is_salary(book, flow) } else { flow.ledger.account_type == "expense" && !flow.is_monthly };
            for flow in flows.iter().filter(is_wanted) {
                *names.entry(&flow.ledger.name).or_default() += flow.amount;
            }
            let largest = names.into_iter().max_by_key(|(name, amount)| (*amount, std::cmp::Reverse(*name)));
            // More on top of the salary than from any other source: the salary itself was the event.
            let salary: Money = flows.iter().filter(|flow| flow.period == month.period && is_salary(book, flow)).map(|flow| flow.amount).sum();
            let on_top = if is_income { salary - regular.iter().filter(|(key, _)| key.0 == month.period).map(|(_, amount)| *amount).sum() } else { Money::ZERO };
            events.push(MonthEvent { note, period: month.period.clone(), is_income, amount, category_name: largest.filter(|(_, amount)| *amount > on_top).map(|(name, _)| name.to_string()) });
        }
    }
    events
}

/// Adds up the income of each member.
fn list_member_income(flows: &[Flow<'_>], regular: &RegularIncome, periods: &[String]) -> Vec<MemberIncome> {
    let mut totals: BTreeMap<Option<String>, Money> = BTreeMap::new();
    for flow in flows.iter().filter(|flow| flow.ledger.account_type == "income" && periods.iter().any(|period| period == flow.period)) {
        *totals.entry(flow.member_id.map(str::to_string)).or_default() += flow.amount;
    }
    let mut rows: Vec<MemberIncome> = totals.into_iter().map(|(member_id, total)| {
        let salary = regular.iter().filter(|(key, _)| key.1 == member_id && periods.contains(&key.0)).map(|(_, amount)| *amount).sum();
        MemberIncome { member_id, is_rest: false, regular: salary, extra: total - salary }
    }).filter(|row| row.regular != Money::ZERO || row.extra != Money::ZERO).collect();
    rows.sort_by_key(|row| -(row.regular + row.extra));
    rows
}

/// Splits what one normal month costs into its groups. (FSD 8.2, `expense_by_group`)
fn build_need(reports: &Reports<'_>, flows: &[Flow<'_>], groups: &[SpendingGroup], to: Date, budget: &dyn Fn(&str, &str) -> Option<Money>) -> MonthlyNeed {
    let year_months: Vec<String> = reports.need_months(to).iter().map(|month| month.period()).collect();
    let recent_months = year_months[year_months.len().saturating_sub(RECENT_MONTHS)..].to_vec();
    let (monthly, occasional): (Vec<&Flow<'_>>, Vec<&Flow<'_>>) = flows.iter().filter(|flow| flow.ledger.account_type == "expense").partition(|flow| flow.is_monthly);
    let sum = |flows: &[&Flow<'_>], months: &[String]| flows.iter().filter(|flow| months.iter().any(|month| month == flow.period)).map(|flow| flow.amount).sum::<Money>();
    let share = |total: Money, count: usize| Money(total.0 / count.max(1) as i64);
    let total = reports.monthly_need(to);
    let (usual, one_off) = (share(sum(&monthly, &recent_months), recent_months.len()), share(sum(&occasional, &year_months), year_months.len()));
    // The three parts always add up to the total. Less than one rupiah is only rounding.
    let rest = total - usual - one_off;
    let untracked = if rest.abs() < Money::from_units(1) { Money::ZERO } else { rest };
    MonthlyNeed {
        total,
        monthly: usual,
        occasional: total - usual - untracked,
        untracked,
        monthly_groups: cost_groups(groups, &monthly, &recent_months, recent_months.len(), &|key| budget(key, "limit")),
        occasional_groups: cost_groups(groups, &occasional, &year_months, year_months.len(), &|_| None),
        recent_months,
        year_months,
    }
}

/// Adds up flows per group over some months, divided by a number of months. Largest first.
fn cost_groups(groups: &[SpendingGroup], flows: &[&Flow<'_>], months: &[String], divisor: usize, limit: &dyn Fn(&str) -> Option<Money>) -> Vec<GroupCost> {
    let mut costs: Vec<GroupCost> = groups.iter().map(|group| {
        let mine: Vec<&&Flow<'_>> = flows.iter().filter(|flow| flow.ledger.account_type == "expense" && group_key(flow.ledger) == group.key && months.iter().any(|month| month == flow.period)).collect();
        // Only categories with spending are worth a link.
        let used: Vec<(String, String)> = group.categories.iter().filter(|(id, _)| mine.iter().any(|flow| flow.ledger.id == *id)).cloned().collect();
        GroupCost {
            group: SpendingGroup { key: group.key.clone(), categories: if group.categories.len() > 1 && !used.is_empty() { used } else { group.categories.clone() } },
            amount: Money(mine.iter().map(|flow| flow.amount).sum::<Money>().0 / divisor.max(1) as i64),
            last_month: mine.iter().filter(|flow| Some(flow.period) == months.last().map(String::as_str)).map(|flow| flow.amount).sum(),
            month_count: mine.iter().map(|flow| flow.period).collect::<BTreeSet<_>>().len(),
            limit: limit(&group.key),
        }
    }).filter(|cost| cost.month_count > 0 && cost.amount != Money::ZERO || cost.limit.is_some()).collect();
    costs.sort_by_key(|cost| -cost.amount);
    costs
}

/// Looks for groups that cost more than their target. (FSD 8.2, `saving_potential`)
///
/// Rules: without a target of the user, the average of the three thriftiest months is one, as
/// long as there are four months to choose from. Months without spending do not count as thrifty.
fn list_ideas(groups: &[SpendingGroup], flows: &[Flow<'_>], need: &MonthlyNeed, budget: &dyn Fn(&str, &str) -> Option<Money>) -> Vec<SavingIdea> {
    let average = |amounts: &[Money]| Money(amounts.iter().copied().sum::<Money>().0 / amounts.len().max(1) as i64);
    let mut ideas: Vec<SavingIdea> = groups.iter().filter_map(|group| {
        let mine: Vec<&Flow<'_>> = flows.iter().filter(|flow| flow.is_monthly && flow.ledger.is_reducible && flow.ledger.account_type == "expense" && group_key(flow.ledger) == group.key).collect();
        let months: Vec<Money> = need.year_months.iter().map(|month| mine.iter().filter(|flow| flow.period == month).map(|flow| flow.amount).sum()).collect();
        let current = average(&months[months.len().saturating_sub(SAVING_MONTHS)..]);
        if current <= Money::ZERO {
            return None;
        }
        let own_target = budget(&group.key, "saving_target");
        let mut thrifty: Vec<Money> = months.iter().copied().filter(|amount| *amount > Money::ZERO).collect();
        thrifty.sort();
        let auto_target = Some(&thrifty).filter(|months| months.len() >= MIN_TARGET_MONTHS && group.key != FIXED_PRICE_GROUP).map(|months| average(&months[..THRIFTY_MONTHS]));
        let target = own_target.or(auto_target);
        Some(SavingIdea { group: group.clone(), months, average: current, target, is_own_target: own_target.is_some(), potential: target.map_or(Money::ZERO, |target| (current - target).max(Money::ZERO)) })
    }).collect();
    ideas.sort_by_key(|idea| (-idea.potential, -idea.average));
    ideas
}

/// Compares the last months with the ones before. (FSD 8.2, `expense_change`)
fn list_changes(groups: &[SpendingGroup], flows: &[Flow<'_>], need: &MonthlyNeed, earlier: &[String]) -> Vec<GroupChange> {
    if earlier.is_empty() {
        return Vec::new();
    }
    let monthly: Vec<&Flow<'_>> = flows.iter().filter(|flow| flow.is_monthly).collect();
    let find = |costs: &[GroupCost], key: &str| costs.iter().find(|cost| cost.group.key == key).map(|cost| cost.amount).unwrap_or_default();
    let before = cost_groups(groups, &monthly, earlier, earlier.len(), &|_| None);
    let mut changes: Vec<GroupChange> = groups.iter().map(|group| GroupChange { group: group.clone(), before: find(&before, &group.key), after: find(&need.monthly_groups, &group.key) })
        .filter(|change| change.before != Money::ZERO || change.after != Money::ZERO).collect();
    changes.sort_by_key(|change| change.before - change.after);
    changes
}

/// Numbers the measures are made of.
struct MetricFacts {
    /// All income of the period.
    total_income: Money,
    /// All spending of the period.
    total_expense: Money,
    /// Untracked transfers of the period.
    total_untracked: Money,
    /// Spending of the period without a known purpose.
    unspecified: Money,
    /// Regular income of one month lately.
    salary: Money,
    /// Emergency fund at the end.
    emergency_fund: Money,
}

/// Compares eight measures with the targets in the settings and the saving targets. (FSD 8.2, `health_metrics`)
///
/// Rules: a measure that would divide by nothing cannot be judged. Values are rounded before
/// they are compared, so the verdict always fits the number on screen. One-off spending has no
/// target, because it follows the needs of the year.
fn build_metrics(book: &Book, need: &MonthlyNeed, ideas: &[SavingIdea], facts: &MetricFacts) -> Vec<HealthMetric> {
    let percent = |part: Money, whole: Money| ratio(part, whole, 100);
    let measure = |code: &'static str, value: Option<i64>, setting: &str, is_minimum: bool| {
        let target = book.setting_number(setting, 0) as i64 * TENTHS;
        let unit = if code == "emergency_months" { MetricUnit::Months } else { MetricUnit::Percent };
        HealthMetric { code, value, target: Some(target), unit, is_good: value.map(|value| if is_minimum { value >= target } else { value <= target }) }
    };
    let money = |code: &'static str, value: Money, target: Option<Money>| HealthMetric { code, value: Some(value.0), target: target.map(|target| target.0), unit: MetricUnit::Money, is_good: target.map(|target| value <= target) };
    // A group without a target leaves the whole measure without one.
    let of_groups = |code: &'static str, keys: &[&str]| {
        let mine: Vec<&SavingIdea> = ideas.iter().filter(|idea| keys.contains(&idea.group.key.as_str())).collect();
        let target: Option<Money> = mine.iter().map(|idea| idea.target).collect::<Option<Vec<Money>>>().filter(|targets| !targets.is_empty()).map(|targets| targets.into_iter().sum());
        money(code, mine.iter().map(|idea| idea.average).sum(), target)
    };
    let potential: Money = ideas.iter().map(|idea| idea.potential).sum();
    let has_targets = ideas.iter().any(|idea| idea.target.is_some());
    let unclear = facts.total_untracked.max(Money::ZERO) + facts.unspecified;
    vec![
        measure("saving_ratio", percent(facts.total_income - facts.total_expense, facts.total_income), "min_saving_ratio", true),
        measure("need_ratio", percent(need.total, facts.salary), "max_need_ratio", false),
        measure("emergency_months", ratio(facts.emergency_fund, need.total, 1), "emergency_fund_months", true),
        measure("untracked_ratio", percent(unclear, facts.total_expense + facts.total_untracked.max(Money::ZERO)), "max_untracked_ratio", false),
        money("monthly_expense", need.monthly, has_targets.then_some(need.monthly - potential)),
        money("occasional_expense", need.occasional, None),
        of_groups("food_expense", &FOOD_GROUPS),
        of_groups("subscription_expense", &[FIXED_PRICE_GROUP]),
    ]
}

/// Divides two amounts and returns tenths, rounded to the nearest one.
fn ratio(part: Money, whole: Money, scale: i64) -> Option<i64> {
    if whole <= Money::ZERO {
        return None;
    }
    Some((part.0 as f64 * (scale * TENTHS) as f64 / whole.0 as f64).round() as i64)
}
