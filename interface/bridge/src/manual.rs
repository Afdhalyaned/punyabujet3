//! Builds the page for data no statement tells, and reads its forms. (FSD module 9)

use crate::transactions::{owner_name, read_amount};
use crate::{flag, text};
use logic::AppError;
use logic::categories::list_categories;
use logic::manual::{IncomeDraft, list_manual_accounts};
use logic::reports::Reports;
use model::{Book, Date, Money};
use serde_json::{Value, json};

/// Balances, regular incomes, notes and the emergency fund. (FSD 9.1)
pub fn manual_page(book: &Book) -> Value {
    let accounts: Vec<Value> = list_manual_accounts(book).into_iter().map(|account| {
        let mut balances: Vec<_> = book.balance_snapshots.iter().filter(|snapshot| snapshot.bank_account_id == account.id).collect();
        balances.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.snapshot_date));
        json!({
            "id": account.id, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "kind": account.kind.as_str(), "has_estimated_spending": account.has_estimated_spending,
            "balances": balances.iter().map(|snapshot| json!({ "id": snapshot.id, "balance": snapshot.balance.0, "date": snapshot.snapshot_date.to_string() })).collect::<Vec<_>>(),
        })
    }).collect();
    let mut incomes: Vec<_> = book.recurring_incomes.iter().collect();
    incomes.sort_by_key(|income| std::cmp::Reverse(income.effective_from));
    let incomes: Vec<Value> = incomes.into_iter().map(|income| json!({
        "id": income.id, "member_id": income.member_id, "owner_name": owner_name(book, income.member_id.as_ref()), "bank_account_id": income.bank_account_id,
        "account_name": book.account(&income.bank_account_id).map(|account| account.name.as_str()), "category_id": income.ledger_account_id,
        "category_name": book.ledger_accounts.iter().find(|ledger| ledger.id == income.ledger_account_id).map(|ledger| ledger.name.as_str()),
        "effective_from": income.effective_from.period(), "amount": income.amount.0,
    })).collect();
    let mut notes: Vec<_> = book.period_notes.iter().collect();
    notes.sort_by(|a, b| b.period.cmp(&a.period).then_with(|| b.kind.cmp(&a.kind)));
    let is_open = |id: &str| book.account(id).filter(|account| account.is_active);
    let pockets: Vec<Value> = book.bank_account_numbers.iter().filter(|number| number.is_active).filter_map(|number| Some((number, is_open(&number.bank_account_id)?))).map(|(number, account)| json!({
        "id": number.id, "label": number.label, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "is_emergency_fund": number.is_emergency_fund,
    })).collect();
    json!({
        "accounts": accounts, "incomes": incomes, "pockets": pockets,
        "notes": notes.iter().map(|note| json!({ "period": note.period, "kind": note.kind, "note": note.note })).collect::<Vec<_>>(),
        "months": Reports::list_months(book).iter().map(|month| month.period()).collect::<Vec<_>>(),
        "members": book.members.iter().map(|member| json!({ "id": member.id, "display_name": member.display_name })).collect::<Vec<_>>(),
        "all_accounts": book.bank_accounts.iter().filter(|account| account.is_active).map(|account| json!({ "id": account.id, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "member_id": account.member_id })).collect::<Vec<_>>(),
        "income_categories": list_categories(book).into_iter().filter(|ledger| ledger.account_type == "income" && ledger.is_active).map(|ledger| json!({ "id": ledger.id, "name": ledger.name, "is_salary": ledger.key == "salary" })).collect::<Vec<_>>(),
    })
}

/// Reads a typed day.
///
/// # Errors
/// Refuses anything but a real day.
pub fn read_day(arguments: &Value, key: &str) -> Result<Date, AppError> {
    Date::parse_iso(text(arguments, key)).ok_or(AppError::new("invalid_date"))
}

/// Reads a typed amount.
///
/// # Errors
/// Refuses text that is no amount.
pub fn read_money(arguments: &Value, key: &str) -> Result<Money, AppError> {
    read_amount(text(arguments, key)).ok_or(AppError::new("unreadable_amount"))
}

/// Reads the form of a regular income.
///
/// # Errors
/// Refuses unreadable months and amounts.
pub fn read_income(arguments: &Value) -> Result<IncomeDraft, AppError> {
    Ok(IncomeDraft {
        member_id: Some(text(arguments, "member_id").to_string()).filter(|id| !id.is_empty()),
        bank_account_id: text(arguments, "account_id").to_string(),
        ledger_account_id: text(arguments, "category_id").to_string(),
        effective_from: Date::parse_period(text(arguments, "effective_from")).ok_or(AppError::new("invalid_period"))?,
        amount: read_money(arguments, "amount")?,
    })
}

/// Reads whether a box is ticked, under its own name for the calls above.
pub fn is_ticked(arguments: &Value) -> bool {
    flag(arguments, "is_active")
}
