//! Builds the fields each page shows, as listed under "Data mapping" in the FSD.
//!
//! Money leaves as cents, dates as `YYYY-MM-DD`, numbers of accounts as their last four digits.

use logic::completeness::{MonthState, build_coverage};
use logic::detection::list_possible_accounts;
use logic::masters::last_digits;
use logic::upload::{FileStatus, LinePlan, Preview, PreviewFile};
use model::{BankAccount, Book, Money, Profile, ProfileKind, StatementLine, TotalIssue};
use serde_json::{Value, json};
use std::collections::HashMap;

/// One card on the start screen. (FSD 1.1)
pub fn profile(profile: &Profile) -> Value {
    json!({
        "id": profile.id, "name": profile.name, "color": profile.color, "is_test": profile.kind == ProfileKind::Test,
        "last_opened_at": profile.last_opened_at,
    })
}

/// Coverage and history of the upload page. (FSD 3.7, 3.8)
pub fn upload_page(book: &Book) -> Value {
    let coverage = build_coverage(book);
    let accounts: Vec<Value> = coverage.accounts.iter().filter_map(|row| Some((book.account(&row.account_id)?, &row.states))).map(|(account, states)| {
        let states: Vec<Value> = states.iter().map(|state| match state {
            MonthState::NotStarted => json!({ "state": "not_started" }),
            MonthState::Missing => json!({ "state": "missing" }),
            MonthState::Partial(day) => json!({ "state": "partial", "covered_until": day.to_string() }),
            MonthState::Complete => json!({ "state": "complete" }),
        }).collect();
        json!({ "account_name": account.name, "owner_name": owner_name(book, account), "is_required": account.is_required, "states": states })
    }).collect();
    let mut history: Vec<Value> = book.statement_files.iter().filter_map(|file| {
        let account = book.account(&file.bank_account_id)?;
        let other_accounts: Vec<Value> = list_possible_accounts(book, file.reader, file.statement_template_id.as_deref()).iter().filter(|id| **id != account.id)
            .filter_map(|id| book.account(id)).map(|other| account_choice(book, other)).collect();
        Some(json!({
            "id": file.id, "file_name": file.file_name, "statement_type": file.reader.as_str(), "uploaded_at": file.uploaded_at, "account_name": account.name, "owner_name": owner_name(book, account),
            "period_start": file.period_start.to_string(), "period_end": file.period_end.to_string(),
            "new_line_count": file.new_line_count, "existing_line_count": file.existing_line_count, "other_accounts": other_accounts,
        }))
    }).collect();
    history.reverse();
    json!({
        "months": coverage.months.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "last_complete_month": coverage.last_complete_month.map(|month| month.to_string()),
        "gaps": coverage.gaps.iter().filter_map(|(id, months)| Some((book.account(id)?, months))).map(|(account, months)| json!({
            "account_name": account.name, "owner_name": owner_name(book, account), "months": months.iter().map(ToString::to_string).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "accounts": accounts, "history": history, "line_count": book.statement_lines.len(),
    })
}

/// Members and accounts. (FSD 2.1)
pub fn master_page(book: &Book) -> Value {
    let mut row_counts: HashMap<&str, usize> = HashMap::new();
    for line in &book.statement_lines {
        *row_counts.entry(&line.bank_account_id).or_default() += 1;
    }
    let members: Vec<Value> = book.members.iter().map(|member| {
        let printed: Vec<&str> = book.member_aliases.iter().filter(|alias| alias.member_id == member.id).map(|alias| alias.printed_name.as_str()).collect();
        json!({ "id": member.id, "display_name": member.display_name, "color": member.color, "is_confirmed": member.is_confirmed, "printed_names": printed })
    }).collect();
    let accounts: Vec<Value> = book.bank_accounts.iter().map(|account| {
        let bank = book.bank(&account.bank_id);
        let pockets: Vec<Value> = book.bank_account_numbers.iter().filter(|number| number.bank_account_id == account.id)
            .map(|number| json!({ "label": number.label, "masked_number": last_digits(&number.number) })).collect();
        let file_keywords: Vec<&str> = book.bank_account_keywords.iter().filter(|item| item.bank_account_id == account.id).map(|item| item.keyword.as_str()).collect();
        json!({
            "id": account.id, "account_name": account.name, "member_id": account.member_id, "owner_name": owner_name(book, account), "kind": account.kind.as_str(),
            "bank_name": bank.map(|bank| bank.name.as_str()), "is_required": account.is_required, "is_confirmed": account.is_confirmed,
            "line_count": row_counts.get(account.id.as_str()).copied().unwrap_or(0), "pockets": pockets, "file_keywords": file_keywords,
        })
    }).collect();
    json!({ "members": members, "accounts": accounts })
}

/// Result of an import of master data. (FSD 2.6)
pub fn import_report(report: &logic::imports::ImportReport) -> Value {
    let counts: Vec<Value> = report.counts.iter().map(|(sheet, count)| json!({ "sheet": sheet, "added": count.added, "updated": count.updated })).collect();
    let problems: Vec<Value> = report.problems.iter().map(|problem| json!({ "sheet": problem.sheet, "row": problem.row, "code": problem.code })).collect();
    json!({ "counts": counts, "problems": problems })
}

/// The preview of an upload. (FSD 3.5)
pub fn preview(preview: &Preview) -> Value {
    let book = &preview.draft;
    let stored: HashMap<&str, &StatementLine> = book.statement_lines.iter().chain(preview.files.iter().flat_map(|file| file.lines.iter().map(|(line, _)| line)))
        .map(|line| (line.id.as_str(), line)).collect();
    let files: Vec<Value> = preview.files.iter().enumerate().map(|(index, file)| preview_file(book, &stored, index, file)).collect();
    json!({ "files": files })
}

/// One file of the preview.
fn preview_file(book: &Book, stored: &HashMap<&str, &StatementLine>, index: usize, file: &PreviewFile) -> Value {
    let account = book.account(&file.account_id);
    let (status, reason) = describe_status(book, &file.status);
    let questions: Vec<Value> = file.lines.iter().enumerate().filter_map(|(line_index, (line, plan))| match plan {
        LinePlan::Possible { existing_id, is_same: None } => Some(json!({
            "line_index": line_index, "date": line.date.to_string(), "amount": line.amount.0,
            "new_line": short_line(line), "existing_line": stored.get(existing_id.as_str()).map(|line| short_line(line)),
        })),
        _ => None,
    }).collect();
    json!({
        "index": index, "file_name": file.name, "status": status, "reason": reason,
        "account_id": file.account_id, "account_name": account.map(|account| account.name.as_str()), "owner_name": account.and_then(|account| owner_name(book, account)),
        "detected_by": file.detected_by.as_str(), "is_investment": account.is_some_and(|account| account.kind == model::AccountKind::Investment),
        "period_start": file.statement.as_ref().map(|statement| statement.period_start.to_string()),
        "period_end": file.statement.as_ref().map(|statement| statement.period_end.to_string()),
        "read_line_count": file.statement.as_ref().map(|statement| statement.lines.len()), "new_line_count": file.new_line_count(), "existing_line_count": file.existing_line_count(), "possible_duplicates": questions,
    })
}

/// Turns a status into its code and the facts its sentence needs.
fn describe_status(book: &Book, status: &FileStatus) -> (&'static str, Value) {
    match status {
        FileStatus::Ready => ("ready", Value::Null),
        FileStatus::Duplicate => ("duplicate", json!({ "code": "stored" })),
        FileStatus::DuplicateInUpload => ("duplicate", json!({ "code": "in_upload" })),
        FileStatus::Locked(was_wrong) => ("locked", json!({ "is_wrong_password": was_wrong })),
        FileStatus::Rejected(code) => ("rejected", json!({ "code": code })),
        FileStatus::Held(issues) => ("held", describe_issue(issues)),
        FileStatus::Unverified => ("unverified", Value::Null),
        FileStatus::NeedsAccount(ids) => {
            let choices: Vec<Value> = ids.iter().filter_map(|id| book.account(id)).map(|account| account_choice(book, account)).collect();
            ("needs_account", json!({ "accounts": choices }))
        }
    }
}

/// Describes the most telling failed check: a difference in money first.
fn describe_issue(issues: &[TotalIssue]) -> Value {
    // A row without a date explains why the total is off, so it comes first.
    let missing: Vec<usize> = issues.iter().filter_map(|issue| if let TotalIssue::MissingDate { row } = issue { Some(*row) } else { None }).collect();
    if !missing.is_empty() {
        return json!({ "code": "missing_date", "rows": missing });
    }
    let mismatch = issues.iter().find_map(|issue| match issue {
        TotalIssue::TotalMismatch { label, difference } => Some(json!({ "code": "total_mismatch", "label": label, "difference": Money::abs(*difference).0 })),
        _ => None,
    });
    mismatch.or_else(|| {
        issues.first().map(|issue| match issue {
            TotalIssue::BrokenBalance { label, rows } => json!({ "code": "broken_balance", "label": label, "rows": rows }),
            TotalIssue::UnreadRows { rows } => json!({ "code": "unread_rows", "rows": rows }),
            TotalIssue::TotalMismatch { .. } | TotalIssue::MissingDate { .. } | TotalIssue::Unverified => Value::Null,
        })
    }).unwrap_or(Value::Null)
}

/// An account as one option of a list.
fn account_choice(book: &Book, account: &BankAccount) -> Value {
    json!({ "id": account.id, "account_name": account.name, "owner_name": owner_name(book, account) })
}

/// Time and description of a row, for comparing two rows.
fn short_line(line: &StatementLine) -> Value {
    json!({ "time": line.time, "description": line.description })
}

/// Name of the owner, or nothing when unknown.
fn owner_name<'a>(book: &'a Book, account: &BankAccount) -> Option<&'a str> {
    account.member_id.as_ref().and_then(|id| book.member(id)).map(|member| member.display_name.as_str())
}
