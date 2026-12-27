//! Builds the dashboard pages. (FSD 8.1 and 8.2)

use crate::transactions::{owner_name, read_amount};
use logic::AppError;
use logic::dashboard::{Dashboard, GroupCost, MetricUnit, SpendingGroup, build_dashboard};
use logic::insights::Projection;
use logic::money_flow::{FlowLink, FlowNode};
use logic::reports::Reports;
use model::{Book, Money};
use serde_json::{Value, json};

/// Everything the dashboard shows for one member or the family, up to a month.
///
/// Rules: the period starts in January, or with the first statement of that year.
///
/// # Errors
/// Refuses a month that cannot be read or a member that is gone.
pub fn dashboard_page(book: &Book, to: &str, member_id: &str) -> Result<Value, AppError> {
    let Some((start, end)) = crate::reports::read_range(book, "", to)? else { return Ok(Value::Null) };
    let member = crate::reports::read_member(book, member_id)?;
    let page = build_dashboard(book, member, start, end);
    let Dashboard { need, .. } = &page;
    Ok(json!({
        "from": start.to_string(), "to": end.to_string(), "member_id": member_id,
        "all_months": Reports::list_months(book).iter().map(|month| month.period()).collect::<Vec<_>>(),
        "members": book.members.iter().map(|member| json!({ "id": member.id, "display_name": member.display_name })).collect::<Vec<_>>(),
        "months": page.months.iter().map(|month| json!({
            "period": month.period, "regular_income": month.regular_income.0, "extra_income": month.extra_income.0, "monthly_expense": month.monthly_expense.0,
            "occasional_expense": month.occasional_expense.0, "untracked": month.untracked.0, "is_complete": month.is_complete,
        })).collect::<Vec<_>>(),
        "events": page.events.iter().map(|event| json!({ "period": event.period, "is_income": event.is_income, "amount": event.amount.0, "category_name": event.category_name, "note": event.note })).collect::<Vec<_>>(),
        "income_by_member": income_by_member(book, &page),
        "total_income": page.total_income.0, "total_expense": page.total_expense.0, "total_untracked": page.total_untracked.0, "net_worth": page.net_worth.0, "net_worth_change": page.net_worth_change.0,
        "need": {
            "total": need.total.0, "monthly": need.monthly.0, "occasional": need.occasional.0, "untracked": need.untracked.0, "recent_months": need.recent_months, "year_months": need.year_months,
            "monthly_groups": costs(&need.monthly_groups), "occasional_groups": costs(&need.occasional_groups),
        },
        "reducible": costs(&page.reducible), "fixed": costs(&page.fixed), "unclear": costs(&page.unclear),
        "ideas": page.ideas.iter().map(|idea| json!({
            "group": group(&idea.group), "months": idea.months.iter().map(|amount| amount.0).collect::<Vec<_>>(), "average": idea.average.0, "target": idea.target.map(|target| target.0),
            "is_own_target": idea.is_own_target, "potential": idea.potential.0,
        })).collect::<Vec<_>>(),
        "changes": page.changes.iter().map(|change| json!({ "group": group(&change.group), "before": change.before.0, "after": change.after.0 })).collect::<Vec<_>>(),
        "earlier_months": page.earlier_months,
        "assets": assets(book, &page), "flow": flow(book, &page),
        "shares": page.shares.iter().map(|share| json!({ "code": share.code, "amount": share.amount.0, "share": share.share, "target": share.target, "is_good": share.is_good })).collect::<Vec<_>>(),
        "pillars": page.pillars.iter().map(|pillar| json!({ "code": pillar.code, "amount": pillar.amount.0, "is_good": pillar.is_good })).collect::<Vec<_>>(),
        "projection": projection(&page),
        "insights": page.insights.iter().map(|insight| json!({
            "code": insight.code, "tone": insight.tone, "amount": insight.amount.0, "other_amount": insight.other_amount.0, "share": insight.share, "group": insight.group.as_ref().map(group), "period": insight.period,
        })).collect::<Vec<_>>(),
        "metrics": page.metrics.iter().map(|metric| json!({ "code": metric.code, "value": metric.value, "target": metric.target, "is_good": metric.is_good, "unit": unit(metric.unit) })).collect::<Vec<_>>(),
    }))
}

/// What is owned by whom, and how it grew. (FSD 8.2, `balance_by_member` and `net_worth_by_month`)
fn assets(book: &Book, page: &Dashboard) -> Value {
    let items: Vec<Value> = page.summary.assets.iter().map(|group| (group, 1)).chain(page.summary.liabilities.iter().map(|group| (group, -1))).flat_map(|(group, sign)| {
        group.items.iter().map(move |item| json!({ "group": group.key, "name": item.name, "member_id": item.member_id, "amount": item.amount.0 * sign, "known_until": item.known_until.map(|day| day.to_string()), "is_outdated": item.is_outdated }))
    }).collect();
    json!({
        "items": items, "total_assets": page.summary.total_assets.0, "total_liabilities": page.summary.total_liabilities.0,
        "by_member": page.summary.by_member.iter().map(|(id, amount)| json!({ "member_id": id, "name": owner_name(book, id.as_ref()), "amount": amount.0 })).collect::<Vec<_>>(),
        "months": page.change.months.iter().map(|month| json!({ "period": month.period, "net_worth": month.net_worth.0 })).collect::<Vec<_>>(),
    })
}

/// Links between income, accounts and spending. Places are named here, so the screen only draws.
fn flow(book: &Book, page: &Dashboard) -> Value {
    let groups = logic::dashboard::list_spending_groups(book);
    let place = |node: &FlowNode| match node {
        FlowNode::Income(id) => json!({ "kind": "income", "id": id, "name": book.ledger_accounts.iter().find(|ledger| ledger.id == *id).map(|ledger| ledger.name.as_str()) }),
        FlowNode::Account(id) | FlowNode::Investment(id) => {
            let account = book.account(id);
            json!({ "kind": if matches!(node, FlowNode::Account(_)) { "account" } else { "investment" }, "id": id, "name": account.map(|account| account.name.as_str()), "owner_name": account.and_then(|account| owner_name(book, account.member_id.as_ref())) })
        }
        FlowNode::Expense(key) => json!({ "kind": "expense", "id": key, "group": groups.iter().find(|found| found.key == *key).map(group) }),
        FlowNode::Untracked => json!({ "kind": "untracked", "id": "untracked" }),
    };
    let links = |links: &[FlowLink]| links.iter().map(|link| json!({ "from": place(&link.from), "to": place(&link.to), "amount": link.amount.0 })).collect::<Vec<_>>();
    json!({ "links": links(&page.flow.links), "moves": links(&page.flow.moves) })
}

/// Where today's habits lead.
fn projection(page: &Dashboard) -> Value {
    let Projection { salary, need, room, room_with_savings, emergency_target, emergency_fund, months_to_fund, months_to_fund_with_savings } = &page.projection;
    json!({
        "salary": salary.0, "need": need.0, "room": room.0, "room_with_savings": room_with_savings.0, "emergency_target": emergency_target.0, "emergency_fund": emergency_fund.0,
        "months_to_fund": months_to_fund, "months_to_fund_with_savings": months_to_fund_with_savings, "month_count": logic::insights::PROJECTED_MONTHS,
    })
}

/// Name of the unit of a measure.
fn unit(unit: MetricUnit) -> &'static str {
    match unit {
        MetricUnit::Percent => "percent",
        MetricUnit::Months => "months",
        MetricUnit::Money => "money",
    }
}

/// Reads the amount of a limit or target. An empty field removes it.
///
/// # Errors
/// Refuses text that is no amount.
pub fn read_budget_amount(text: &str) -> Result<Option<Money>, AppError> {
    if text.trim().is_empty() { Ok(None) } else { read_amount(text).map(Some).ok_or(AppError::new("unreadable_amount")) }
}

/// Income per member with names.
fn income_by_member(book: &Book, page: &Dashboard) -> Vec<Value> {
    page.income_by_member.iter().map(|row| json!({ "member_id": row.member_id, "name": owner_name(book, row.member_id.as_ref()), "is_rest": row.is_rest, "regular": row.regular.0, "extra": row.extra.0 })).collect()
}

/// Groups with their numbers.
fn costs(costs: &[GroupCost]) -> Vec<Value> {
    costs.iter().map(|cost| json!({
        "group": group(&cost.group), "amount": cost.amount.0, "last_month": cost.last_month.0, "month_count": cost.month_count, "limit": cost.limit.map(|limit| limit.0), "over_limit": cost.over_limit().map(|over| over.0),
    })).collect()
}

/// A group with its categories.
fn group(group: &SpendingGroup) -> Value {
    json!({ "key": group.key, "categories": group.categories.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>() })
}
