//! Builds the transaction list, the review box and the Excel export. (FSD modules 5 and 6)

use infrastructure::master_excel::{TransactionRow, write_transactions};
use logic::AppError;
use logic::corrections::{Correction, RuleDraft};
use logic::masters::last_digits;
use logic::reports::Reports;
use logic::review::{list_review_groups, list_untracked_accounts};
use logic::transactions::{Place, Transaction, TransactionFilter, TransactionKind, list_transactions, search_transactions, sum_transactions};
use model::{Book, Date, Money};
use serde_json::{Value, json};

/// Rows shown at first and added with every "show more".
const PAGE_SIZE: usize = 100;
/// Column titles of the export, as keys of the screen's words.
const EXPORT_COLUMNS: [&str; 12] = ["date", "time", "description", "note", "account", "owner", "kind", "category", "frequency", "period", "amount", "review"];

/// The filtered list with totals and all choices for the filters. (FSD 5.1)
pub fn transactions_page(book: &Book, filter: &Value, count: usize) -> Value {
    let rows = search_transactions(list_transactions(book), &read_filter(filter));
    let unreadable: Vec<&str> = ["min_amount", "max_amount"].into_iter().filter(|key| filter[*key].as_str().is_some_and(|text| !text.trim().is_empty() && read_amount(text).is_none())).collect();
    let totals = sum_transactions(&rows);
    json!({
        "rows": rows.iter().take(count.max(PAGE_SIZE)).map(|row| transaction(book, row)).collect::<Vec<_>>(), "page_size": PAGE_SIZE,
        "count": rows.len(), "total_in": totals.total_in.0, "total_out": totals.total_out.0, "net": (totals.total_in - totals.total_out).0,
        "months": Reports::list_months(book).iter().map(|month| month.period()).collect::<Vec<_>>(),
        "members": members(book), "accounts": accounts(book), "categories": categories(book),
        "is_empty_profile": book.statement_lines.is_empty() && book.journal_entries.is_empty(), "unreadable_filters": unreadable,
        "unpaid_investments": crate::reports::unpaid_investments(book),
        "kinds": TransactionKind::ALL.map(TransactionKind::as_str),
        "saved_filters": book.saved_filters.iter().map(|item| json!({ "id": item.id, "name": item.name, "filter": serde_json::from_str::<Value>(&item.criteria).unwrap_or_default() })).collect::<Vec<_>>(),
    })
}

/// The review box. (FSD 6.1)
pub fn review_page(book: &Book) -> Value {
    let rows = list_transactions(book);
    let groups: Vec<Value> = list_review_groups(&rows).iter().map(|group| json!({
        "group_title": group.title, "review_reason": group.reason, "direction": group.direction, "total_amount": group.total_amount.0, "entry_count": group.keys.len(),
        "first_date": group.first_date.to_string(), "last_date": group.last_date.to_string(), "category_id": group.category_id, "kind": group.kind.as_str(),
        "number": group.number, "keys": keys(&group.keys),
    })).collect();
    let untracked: Vec<Value> = list_untracked_accounts(book, &rows).iter().filter_map(|item| Some((item, book.account(&item.account_id)?))).map(|(item, account)| json!({
        "account_id": item.account_id, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "untracked_amount": item.amount.0, "entry_count": item.keys.len(),
        "first_date": item.first_date.to_string(), "last_date": item.last_date.to_string(),
    })).collect();
    json!({
        "groups": groups, "untracked": untracked, "review_count": rows.iter().filter(|row| !row.review_reason.is_empty()).count(),
        "categories": categories(book), "members": members(book), "accounts": accounts(book),
    })
}

/// Writes the filtered list as an Excel file. (FSD 5.3)
///
/// The screen sends its own words for titles, kinds and frequencies, so both look the same.
///
/// # Errors
/// Fails when the workbook cannot be built.
pub fn export_transactions(book: &Book, filter: &Value, words: &Value) -> Result<Vec<u8>, AppError> {
    let word = |key: &str| words[key].as_str().unwrap_or(key).to_string();
    let rows: Vec<TransactionRow> = search_transactions(list_transactions(book), &read_filter(filter)).iter().map(|row| {
        let from = place_name(&row.place);
        TransactionRow {
            date: Some(row.date),
            time: row.time.clone(),
            description: if row.description.starts_with("calculated.") { word(&row.description) } else { row.description.clone() },
            note: row.note.clone(),
            account: row.other_place.as_ref().map_or_else(|| from.clone(), |other| format!("{from} → {}", place_name(other))),
            owner: owner_name(book, row.member_id.as_ref()).unwrap_or_default().to_string(),
            kind: word(row.kind.as_str()),
            category: row.category_name.clone(),
            frequency: if row.frequency.is_empty() { String::new() } else { word(&row.frequency) },
            period: row.period.clone(),
            amount: row.amount,
            review: if row.review_reason.is_empty() { String::new() } else { word(&row.review_reason) },
        }
    }).collect();
    let titles = EXPORT_COLUMNS.map(|column| word(&format!("column_{column}")));
    write_transactions(&word("sheet"), &titles.each_ref().map(String::as_str), &rows)
}

/// Reads the transactions a command is about.
pub fn read_keys(arguments: &Value) -> Vec<(String, u32)> {
    let read = |item: &Value| Some((item["key"].as_str()?.to_string(), item["occurrence"].as_u64()?.try_into().ok()?));
    arguments["keys"].as_array().into_iter().flatten().filter_map(read).collect()
}

/// Reads new values. A missing field stays as it is.
pub fn read_correction(arguments: &Value) -> Correction {
    let read = |key: &str| arguments[key].as_str().map(str::to_string);
    Correction { category_id: read("category_id").filter(|id| !id.is_empty()), frequency: read("frequency"), period: read("period"), note: read("note") }
}

/// Reads a rule that is about to be made.
pub fn read_rule(arguments: &Value) -> RuleDraft {
    let read = |key: &str| arguments[key].as_str().unwrap_or_default().to_string();
    RuleDraft { keyword: read("keyword"), direction: read("direction"), category_id: read("category_id") }
}

/// Reads the filters of the screen.
fn read_filter(filter: &Value) -> TransactionFilter {
    let read = |key: &str| filter[key].as_str().unwrap_or_default().to_string();
    let amount = |key: &str| read_amount(&read(key));
    let day = |key: &str| Date::parse_iso(&read(key));
    TransactionFilter {
        text: read("text"), month: read("month"), first_date: day("first_date"), last_date: day("last_date"), period: read("period"), first_period: read("first_period"), last_period: read("last_period"), member_id: read("member_id"), account_id: read("account_id"), number_id: read("number_id"), kind: read("kind"),
        category_id: read("category_id"), frequency: read("frequency"), min_amount: amount("min_amount"), max_amount: amount("max_amount"), is_review_only: read("status") == "needs_review",
    }
}

/// Reads a typed amount such as `300000`, `300.000` or `Rp300.000`.
pub fn read_amount(text: &str) -> Option<Money> {
    Money::parse_indonesian(text.to_lowercase().replace([' ', '.'], "").trim_start_matches("rp"))
}

/// One row of the list. The `own_` fields hold only what the user chose, not what follows from it.
fn transaction(book: &Book, row: &Transaction) -> Value {
    let correction = book.posting_overrides.iter().find(|item| row.is_corrected && item.dedup_key == row.key && item.occurrence == row.occurrence);
    json!({
        "own_frequency": correction.map(|item| item.frequency.as_str()).unwrap_or_default(), "own_period": correction.map(|item| item.period.as_str()).unwrap_or_default(),
        "is_calculated": row.description.starts_with("calculated."),
        "key": row.key, "occurrence": row.occurrence, "date": row.date.to_string(), "time": row.time, "description": row.description, "raw_description": row.raw_description, "note": row.note,
        "account_name": place_name(&row.place), "other_account_name": row.other_place.as_ref().map(place_name), "owner_name": owner_name(book, row.member_id.as_ref()), "kind": row.kind.as_str(),
        "category_id": row.category_id, "category_name": row.category_name, "amount": row.amount.0, "frequency": row.frequency, "period": row.period, "category_source": row.source,
        "review_reason": row.review_reason, "is_corrected": row.is_corrected, "is_matched": row.source == "matched_transfer",
        "title": logic::review::group_title(&row.description),
    })
}

/// Writes account and pocket as one name.
fn place_name(place: &Place) -> String {
    if place.pocket.is_empty() || place.account_name.contains(&place.pocket) { place.account_name.clone() } else { format!("{}, {}", place.account_name, place.pocket) }
}

/// Writes correction keys.
fn keys(keys: &[(String, u32)]) -> Vec<Value> {
    keys.iter().map(|(key, occurrence)| json!({ "key": key, "occurrence": occurrence })).collect()
}

/// Members as choices.
fn members(book: &Book) -> Vec<Value> {
    book.members.iter().map(|member| json!({ "id": member.id, "display_name": member.display_name })).collect()
}

/// Accounts with their pockets as choices.
fn accounts(book: &Book) -> Vec<Value> {
    book.bank_accounts.iter().filter(|account| account.is_active).map(|account| {
        let pockets: Vec<Value> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id)
            .map(|number| json!({ "id": number.id, "label": number.label, "masked_number": last_digits(&number.number) })).collect();
        json!({ "id": account.id, "account_name": account.name, "owner_name": owner_name(book, account.member_id.as_ref()), "pockets": pockets })
    }).collect()
}

/// Income and expense categories in the order of their codes. Hidden ones are marked, because a
/// transaction may still use them.
fn categories(book: &Book) -> Vec<Value> {
    logic::categories::list_categories(book).iter().map(|ledger| json!({ "id": ledger.id, "name": ledger.name, "type": ledger.account_type, "is_active": ledger.is_active })).collect()
}

/// Name of a member, or nothing when unknown.
pub fn owner_name<'a>(book: &'a Book, id: Option<&String>) -> Option<&'a str> {
    id.and_then(|id| book.member(id)).map(|member| member.display_name.as_str())
}
