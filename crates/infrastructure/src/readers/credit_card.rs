//! Bank Mandiri credit card bill.

use super::{clean_text, find_groups, new_line, pattern, read_date, require};
use crate::pdf::{Page, PdfContent};
use model::{Money, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};

/// Reads a credit card bill.
///
/// Rules: a row has two dates and an amount. `CR` behind the amount is money back or a payment.
/// The period runs from the day after the previous print date up to this print date.
/// Check: previous bill + purchases − payments = this bill.
pub fn read(pdf: &PdfContent, first_page: &str) -> Result<ParsedStatement, ReadError> {
    let printed = read_date(&find_groups(first_page, r"(?m)^(\d\d)-(\w{3})-(\d\d)\s+\d\d-\w{3}-\d\d")?, 1)?;
    let number = find_groups(first_page, r"\d{4} [\d*]{4} \*{4} (\d{4})")?[1].to_string();
    let owner_name = clean_text(require(first_page.lines().nth(1))?);
    let row_pattern = pattern(r"^(\d\d)-(\w{3})-(\d\d)\s+\d\d-\w{3}-\d\d\s+(.+?)\s+([\d,]+\.\d\d)\s*(CR)?$");
    let foreign = pattern(r"\((\w{3} [\d.,]+ x [\d.,]+)\)");
    let previous_pattern = pattern(r"Tagihan Bulan Lalu\s+([\d,]+\.\d\d)\s*(CR)?");
    let total_pattern = pattern(r"SUB-TOTAL\s+([\d,]+\.\d\d)\s*(CR)?");

    let texts: Vec<String> = pdf.pages.iter().map(Page::text).collect();
    let rows: Vec<&str> = texts.iter().flat_map(|text| text.lines()).collect();
    let mut lines = Vec::new();
    let (mut previous_bill, mut current_bill) = (None, None);
    for (index, row) in rows.iter().enumerate() {
        if let Some(groups) = row_pattern.captures(row.trim()) {
            // Foreign purchases print the original amount and rate on the next row.
            let rate = rows.get(index + 1).and_then(|next| foreign.captures(next)).map(|rate| format!(" ({})", &rate[1])).unwrap_or_default();
            let amount = require(Money::parse_english(&groups[5]))?;
            let amount = if groups.get(6).is_some() { amount } else { -amount };
            lines.push(new_line(0, read_date(&groups, 1)?, amount, &format!("{}{rate}", &groups[4]), "Credit card"));
        }
        if previous_bill.is_none() && let Some(groups) = previous_pattern.captures(row) {
            previous_bill = Some(read_bill(&groups)?);
        }
        if let Some(groups) = total_pattern.captures(row) {
            current_bill = Some(read_bill(&groups)?);
            break;
        }
    }
    let (previous, current) = (require(previous_bill)?, require(current_bill)?);
    let label = "Mandiri".to_string();
    let movement: Money = lines.iter().map(|line| line.amount).sum();
    let difference = current - (previous - movement);
    let issues = if difference == Money::ZERO { Vec::new() } else { vec![TotalIssue::TotalMismatch { label: label.clone(), difference }] };
    Ok(ParsedStatement {
        reader: ReaderKind::MandiriCreditCard,
        template_id: None,
        owner_name,
        period_start: printed.previous_month().next_day(),
        period_end: printed,
        // A bill is debt, so the account's balance is its opposite.
        pockets: vec![ParsedPocket { number: Some(number), label, opening_balance: Some(-previous), closing_balance: Some(-current) }],
        lines,
        totals: StatementTotals { previous_bill, current_bill, coin_discount: None },
        issues,
    })
}

/// Reads a bill amount. `CR` means the bank owes the card holder.
fn read_bill(groups: &regex::Captures<'_>) -> Result<Money, ReadError> {
    let amount = require(Money::parse_english(&groups[1]))?;
    Ok(if groups.get(2).is_some() { -amount } else { amount })
}
