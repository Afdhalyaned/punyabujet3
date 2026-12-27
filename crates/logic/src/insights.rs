//! Feature 8.2, pages "Lifestyle", "Pelajaran" and "Proyeksi": what the numbers of the dashboard mean.
//!
//! Boundary: no sentences. An insight is a code with its numbers, and the screen writes the text.

use crate::dashboard::{Dashboard, GroupChange, SpendingGroup};
use model::Money;

/// Tenths of a percent in a whole.
const WHOLE: i64 = 1000;
/// The 50/30/20 rule: most for needs, for wants, and least to put aside, in tenths of a percent.
const SHARE_TARGETS: [(&str, i64); 3] = [("need", 500), ("want", 300), ("saving", 200)];
/// Extra income is worth a word from this share of all income on.
const NOTABLE_EXTRA: i64 = 100;
/// Months the projection looks ahead.
pub const PROJECTED_MONTHS: usize = 12;

/// Part of the income that went to one purpose. (FSD 8.2, `spending_share`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpendingShare {
    /// `need`, `want`, `saving`, `social` or `unclear`.
    pub code: &'static str,
    /// Total of the period.
    pub amount: Money,
    /// Tenths of a percent of the income, or nothing without income.
    pub share: Option<i64>,
    /// Limit of the 50/30/20 rule, a minimum for `saving`.
    pub target: Option<i64>,
    /// Whether the share keeps to its target.
    pub is_good: Option<bool>,
}

/// One pillar of financial health as FinHealth names them. (FSD 8.2, `finhealth_pillars`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pillar {
    /// `spend`, `save`, `borrow` or `plan`.
    pub code: &'static str,
    /// The number it is judged by.
    pub amount: Money,
    /// The verdict, or nothing when statements cannot tell.
    pub is_good: Option<bool>,
}

/// Where the money leads if nothing changes. (FSD 8.2, `projected_remaining`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Projection {
    /// Newest regular income of one month.
    pub salary: Money,
    /// What one normal month costs.
    pub need: Money,
    /// Salary minus need.
    pub room: Money,
    /// The same when every saving target is reached.
    pub room_with_savings: Money,
    /// What the emergency fund should hold.
    pub emergency_target: Money,
    /// What it holds.
    pub emergency_fund: Money,
    /// Months until the fund is full, or nothing when it never fills up. (`months_to_emergency_fund`)
    pub months_to_fund: Option<i64>,
    /// The same when every saving target is reached.
    pub months_to_fund_with_savings: Option<i64>,
}

/// One lesson from the numbers. (FSD 8.2, `insight_texts`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Insight {
    /// Stable code, also the key of its sentence.
    pub code: &'static str,
    /// `good`, `warn` or `info`.
    pub tone: &'static str,
    /// Main amount.
    pub amount: Money,
    /// Second amount, zero when unused.
    pub other_amount: Money,
    /// Tenths of a percent, zero when unused.
    pub share: i64,
    /// Group it is about.
    pub group: Option<SpendingGroup>,
    /// Month it is about, or empty.
    pub period: String,
}

/// Facts the dashboard knows besides its own fields.
pub(crate) struct OutlookFacts {
    /// Spending of the period per purpose: `need`, `want`, `social` and `unclear`.
    pub(crate) by_purpose: [Money; 4],
    /// Newest regular income of one month.
    pub(crate) salary: Money,
    /// Months the emergency fund should last.
    pub(crate) emergency_months: i64,
}

/// Compares the purposes of all spending with the 50/30/20 rule.
///
/// Rules: untracked transfers are unclear, so they are neither spent nor put aside. The parts
/// always add up to the income, and `saving` turns negative when more was spent than earned.
pub(crate) fn build_shares(page: &Dashboard, facts: &OutlookFacts) -> Vec<SpendingShare> {
    let [need, want, social, unclear] = facts.by_purpose;
    let unclear = unclear + page.total_untracked.max(Money::ZERO);
    let saving = page.total_income - need - want - social - unclear;
    [("need", need), ("want", want), ("saving", saving), ("social", social), ("unclear", unclear)].into_iter().map(|(code, amount)| {
        let share = part_of(amount, page.total_income);
        let target = SHARE_TARGETS.iter().find(|(name, _)| *name == code).map(|(_, target)| *target);
        let is_good = share.zip(target).map(|(share, target)| if code == "saving" { share >= target } else { share <= target });
        SpendingShare { code, amount, share, target, is_good }
    }).collect()
}

/// Judges the four pillars.
///
/// Rules: spending is healthy below the income, saving with a full emergency fund, and debt when
/// the money in banks and wallets could pay it today. Plans leave no trace in statements.
pub(crate) fn build_pillars(page: &Dashboard, projection: &Projection) -> Vec<Pillar> {
    let left = page.total_income - page.total_expense - page.total_untracked.max(Money::ZERO);
    let cash = page.summary.assets.iter().filter(|group| group.key == "bank_and_wallet").map(|group| group.amount).sum::<Money>();
    let debt = page.summary.total_liabilities;
    vec![
        Pillar { code: "spend", amount: left, is_good: (page.total_income > Money::ZERO).then_some(left >= Money::ZERO) },
        Pillar { code: "save", amount: projection.emergency_fund, is_good: (projection.emergency_target > Money::ZERO).then_some(projection.emergency_fund >= projection.emergency_target) },
        Pillar { code: "borrow", amount: debt, is_good: Some(debt <= cash) },
        Pillar { code: "plan", amount: Money::ZERO, is_good: None },
    ]
}

/// Looks ahead with the newest salary and today's habits.
pub(crate) fn build_projection(page: &Dashboard, facts: &OutlookFacts) -> Projection {
    let need = page.need.total;
    let potential: Money = page.ideas.iter().map(|idea| idea.potential).sum();
    let room = facts.salary - need;
    let (emergency_target, emergency_fund) = (Money(need.0 * facts.emergency_months), page.summary.emergency_fund);
    let missing = (emergency_target - emergency_fund).max(Money::ZERO);
    let months = |room: Money| if missing == Money::ZERO { Some(0) } else if room <= Money::ZERO { None } else { Some((missing.0 + room.0 - 1) / room.0) };
    Projection {
        salary: facts.salary, need, room, room_with_savings: room + potential, emergency_target, emergency_fund,
        months_to_fund: months(room), months_to_fund_with_savings: months(room + potential),
    }
}

/// Picks the lessons worth reading, the most important ones first.
///
/// Rules: fixed patterns only. A lesson without enough data, or about nothing, is left out.
pub(crate) fn list_insights(page: &Dashboard, projection: &Projection) -> Vec<Insight> {
    let mut found = Vec::new();
    if projection.salary > Money::ZERO {
        let (code, tone) = if projection.room < Money::ZERO { ("need_over_salary", "warn") } else { ("need_within_salary", "good") };
        found.push(Insight { code, tone, amount: projection.room.abs(), other_amount: projection.need, ..Insight::default() });
    }
    let saved = page.total_income - page.total_expense;
    if let Some(share) = part_of(saved.abs(), page.total_income) {
        let (code, tone) = if saved < Money::ZERO { ("overspent", "warn") } else { ("saved", "good") };
        found.push(Insight { code, tone, amount: saved.abs(), share, ..Insight::default() });
    }
    let extra: Money = page.months.iter().map(|month| month.extra_income).sum();
    if let Some(share) = part_of(extra, page.total_income).filter(|share| *share >= NOTABLE_EXTRA) {
        found.push(Insight { code: "extra_income", tone: "info", amount: extra, share, ..Insight::default() });
    }
    found.extend(find_hardest_month(page));
    let costs = [&page.reducible, &page.fixed].into_iter().flatten();
    if let Some(top) = costs.max_by_key(|cost| cost.amount) {
        found.push(Insight { code: "top_group", tone: "info", amount: top.amount, share: part_of(top.amount, page.total_expense).unwrap_or_default(), group: Some(top.group.clone()), ..Insight::default() });
    }
    let growth = |change: &GroupChange| change.after - change.before;
    if let Some(rise) = page.changes.first().filter(|change| growth(change) > Money::ZERO) {
        found.push(Insight { code: "biggest_rise", tone: "warn", amount: growth(rise), group: Some(rise.group.clone()), ..Insight::default() });
    }
    if let Some(drop) = page.changes.last().filter(|change| growth(change) < Money::ZERO) {
        found.push(Insight { code: "biggest_drop", tone: "good", amount: growth(drop).abs(), group: Some(drop.group.clone()), ..Insight::default() });
    }
    if page.need.occasional > Money::ZERO {
        found.push(Insight { code: "occasional", tone: "info", amount: page.need.occasional, share: part_of(page.need.occasional, page.need.total).unwrap_or_default(), ..Insight::default() });
    }
    if let Some(idea) = page.ideas.first().filter(|idea| idea.potential > Money::ZERO) {
        found.push(Insight { code: "saving_idea", tone: "info", amount: idea.potential, other_amount: idea.target.unwrap_or_default(), group: Some(idea.group.clone()), ..Insight::default() });
    }
    if projection.emergency_target > Money::ZERO {
        let missing = projection.emergency_target - projection.emergency_fund;
        let (code, tone) = if missing > Money::ZERO { ("emergency_short", "warn") } else { ("emergency_full", "good") };
        found.push(Insight { code, tone, amount: missing.max(Money::ZERO), other_amount: projection.emergency_target, ..Insight::default() });
    }
    if page.total_untracked > Money::ZERO {
        found.push(Insight { code: "untracked", tone: "warn", amount: page.total_untracked, ..Insight::default() });
    }
    found
}

/// Finds the month in which spending went over the income the most.
fn find_hardest_month(page: &Dashboard) -> Option<Insight> {
    let over = |month: &crate::dashboard::DashboardMonth| month.monthly_expense + month.occasional_expense - month.regular_income - month.extra_income;
    let count = page.months.iter().filter(|month| over(month) > Money::ZERO).count();
    let hardest = page.months.iter().max_by_key(|month| over(month)).filter(|month| over(month) > Money::ZERO)?;
    Some(Insight { code: "hardest_month", tone: "warn", amount: over(hardest), share: count as i64, period: hardest.period.clone(), ..Insight::default() })
}

/// Returns a part in tenths of a percent, or nothing when there is no whole.
fn part_of(part: Money, whole: Money) -> Option<i64> {
    (whole > Money::ZERO).then(|| (part.0 as f64 * WHOLE as f64 / whole.0 as f64).round() as i64)
}
