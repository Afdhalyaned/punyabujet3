//! Builds the reports page: the four reports of module 7 with their checks.

use logic::AppError;
use logic::reports::{AssetGroup, CashFlowItem, CategoryAmount, NetWorthMonth, Reports};
use model::{Book, Date};
use serde_json::{Value, json};

/// All reports of one period. (FSD 7.1 to 7.5)
///
/// Rules: without a period, the report runs from January up to the last complete month.
///
/// # Errors
/// Refuses a month that cannot be read or a member that is gone.
pub fn reports_page(book: &Book, from: &str, to: &str, member_id: &str) -> Result<Value, AppError> {
    let Some((start, end)) = read_range(book, from, to)? else { return Ok(Value::Null) };
    let member = read_member(book, member_id)?;
    let member_name = |id: &Option<String>| id.as_ref().and_then(|id| book.member(id)).map(|member| member.display_name.clone());
    let reports = Reports::new(book, member);
    let summary = reports.build_asset_summary(end);
    let change = reports.build_net_worth_change(start, end);
    let flow = reports.build_cash_flow(start, end);
    let income_expense = reports.build_income_expense(start, end);
    let checks: Vec<Value> = reports.run_checks(start, end).iter().map(|check| json!({ "code": check.code, "label": check.label, "difference": check.difference.0 })).collect();
    let group = |group: &AssetGroup| json!({
        "key": group.key, "amount": group.amount.0,
        "items": group.items.iter().map(|item| json!({
            "name": item.name, "owner_name": member_name(&item.member_id), "amount": item.amount.0,
            "known_until": item.known_until.map(|day| day.to_string()), "is_outdated": item.is_outdated,
        })).collect::<Vec<_>>(),
    });
    let month = |row: &NetWorthMonth| json!({
        "period": row.period, "income": row.income.0, "expense": row.expense.0, "net_savings": row.net_savings().0, "investment_gain": row.investment_gain.0,
        "added_opening_balance": row.added_opening_balance.0, "unexplained": row.unexplained.0, "member_transfers": row.member_transfers.0, "net_worth": row.net_worth.0,
    });
    let categories = |rows: &[CategoryAmount]| rows.iter().map(|row| json!({ "name": row.name, "amount": row.amount.0, "monthly": row.monthly.0 })).collect::<Vec<_>>();
    let items = |rows: &[CashFlowItem]| rows.iter().map(|row| json!({ "name": row.name, "key": row.key, "amount": row.amount.0 })).collect::<Vec<_>>();
    Ok(json!({
        "from": start.to_string(), "to": end.to_string(), "member_id": member_id,
        "months": Reports::list_months(book).iter().map(|month| month.period()).collect::<Vec<_>>(),
        "members": book.members.iter().map(|member| json!({ "id": member.id, "display_name": member.display_name, "color": member.color })).collect::<Vec<_>>(),
        "review_count": book.journal_entries.iter().filter(|entry| entry.status == "needs_review").count(),
        "emergency_fund_months": book.setting_number("emergency_fund_months", 0),
        "checks": checks, "unpaid_investments": unpaid_investments(book),
        "assets": {
            "net_worth": summary.net_worth.0, "net_worth_change": summary.net_worth_change.0, "total_assets": summary.total_assets.0, "total_liabilities": summary.total_liabilities.0,
            "untracked_balance": summary.untracked_balance.0, "asset_groups": summary.assets.iter().map(group).collect::<Vec<_>>(), "liability_groups": summary.liabilities.iter().map(group).collect::<Vec<_>>(),
            "emergency_fund": summary.emergency_fund.0, "monthly_need": summary.monthly_need.0,
            "balance_by_member": summary.by_member.iter().map(|(id, amount)| json!({ "name": member_name(id), "amount": amount.0 })).collect::<Vec<_>>(),
        },
        "net_worth_change": { "opening_net_worth": change.opening_net_worth.0, "months": change.months.iter().map(month).collect::<Vec<_>>(), "total": month(&change.total) },
        "income_expense": {
            "income": categories(&income_expense.income), "expense": categories(&income_expense.expense), "total_income": income_expense.total_income.0, "total_expense": income_expense.total_expense.0,
            "monthly_expense": income_expense.monthly_expense.0, "untracked_total": income_expense.untracked_total.0,
        },
        "cash_flow": {
            "opening_cash": flow.opening_cash.0, "operating": items(&flow.operating), "investing": items(&flow.investing), "financing": items(&flow.financing),
            "added_opening_balance": flow.added_opening_balance.0, "member_transfers": flow.member_transfers.0, "closing_cash": flow.closing_cash.0,
        },
    }))
}

/// Finds the first and last day of a period, or nothing for an empty profile.
///
/// # Errors
/// Refuses a month that cannot be read.
pub fn read_range(book: &Book, from: &str, to: &str) -> Result<Option<(Date, Date)>, AppError> {
    let Some(default_end) = Reports::default_end(book) else { return Ok(None) };
    let read = |text: &str| Date::parse_period(text).ok_or(AppError::with_hint("invalid_argument", "period"));
    let end = if to.is_empty() { default_end } else { read(to)?.last_of_month() };
    let start = if from.is_empty() { Date { month: 1, day: 1, ..end } } else { read(from)? }.min(end.first_of_month());
    // Before the first statement there is nothing to tell.
    let first_month = Reports::list_months(book).first().copied().unwrap_or(start);
    Ok(Some((start.max(first_month.min(end.first_of_month())), end)))
}

/// Reads the chosen member. Empty text means the whole family.
///
/// # Errors
/// Refuses a member that is gone.
pub fn read_member<'a>(book: &Book, member_id: &'a str) -> Result<Option<&'a str>, AppError> {
    let member = Some(member_id).filter(|id| !id.is_empty());
    if member.is_some_and(|id| book.member(id).is_none()) { Err(AppError::new("member_not_found")) } else { Ok(member) }
}

/// Investment accounts that wait for the bank row that paid for them.
pub fn unpaid_investments(book: &Book) -> Vec<Value> {
    logic::reports::list_unpaid_investments(book).iter().filter_map(|(id, count)| Some(json!({ "account_name": book.account(id)?.name, "line_count": count }))).collect()
}
