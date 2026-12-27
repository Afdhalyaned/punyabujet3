//! GoPay monthly history.

use super::{clean_text, find_groups, new_line, pattern, read_date, require};
use crate::pdf::{PdfContent, group_rows, join_words};
use model::{Date, Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};

/// Vertical distance of words that belong to one printed row.
const ROW_GAP: f32 = 3.0;
/// Words may start slightly left of their column title.
const COLUMN_SLACK: f32 = 3.0;

/// A transaction while its rows are still being collected.
struct OpenRow {
    /// Date.
    date: Date,
    /// Time, printed one row below the date.
    time: String,
    /// Merchant or person.
    name: Vec<String>,
    /// Transaction id, which wraps over several rows.
    id: String,
    /// Payment method.
    method: Vec<String>,
    /// Amount.
    amount: Money,
    /// Coins are loyalty points, not money.
    is_coins: bool,
}

/// Reads a GoPay history.
///
/// Rules: a transaction starts with a date. An amount without `Rp` is coins and is left out.
/// Check: incoming money equals the printed total. Outgoing money may be higher than printed,
/// but only by the coins used, because coins paid that part.
pub fn read(pdf: &PdfContent, first_page: &str) -> Result<ParsedStatement, ReadError> {
    let period = find_groups(first_page, r"Periode transaksi : (\d+) (\w+) (\d{4}) - (\d+) (\w+) (\d{4})")?;
    let phone = format!("0{}", &find_groups(first_page, r"\+62(\d+)")?[1]);
    let owner_name = clean_text(require(first_page.lines().nth(1))?);
    let totals = find_groups(first_page, r"(?m)^[\d.]+\s+([\d.]+)\s+Rp([\d.]+)\s+Rp([\d.]+)$")?;
    let total = |index: usize| require(Money::parse_indonesian(&totals[index]));
    let (coins_used, printed_in, printed_out) = (total(1)?, total(2)?, total(3)?);

    let mut rows: Vec<OpenRow> = Vec::new();
    for page in &pdf.pages {
        rows.extend(read_page_rows(group_rows(page.tight_words(), ROW_GAP))?);
    }
    let lines: Vec<ParsedLine> = rows.into_iter().filter(|row| !row.is_coins).map(finish_row).collect();
    let read_in: Money = lines.iter().map(|line| line.amount).filter(|amount| *amount > Money::ZERO).sum();
    let read_out = -lines.iter().map(|line| line.amount).filter(|amount| *amount < Money::ZERO).sum::<Money>();
    let coin_discount = read_out - printed_out;
    let label = "GoPay".to_string();
    let mut issues = Vec::new();
    if read_in != printed_in {
        issues.push(TotalIssue::TotalMismatch { label: label.clone(), difference: printed_in - read_in });
    }
    if coin_discount < Money::ZERO || coin_discount > coins_used {
        issues.push(TotalIssue::TotalMismatch { label: label.clone(), difference: -coin_discount });
    }
    Ok(ParsedStatement {
        reader: ReaderKind::Gopay,
        template_id: None,
        owner_name,
        period_start: read_date(&period, 1)?,
        period_end: read_date(&period, 4)?,
        pockets: vec![ParsedPocket { number: Some(phone), label, opening_balance: None, closing_balance: None }],
        lines,
        totals: StatementTotals { coin_discount: Some(coin_discount), ..StatementTotals::default() },
        issues,
    })
}

/// Collects the transactions of one page.
fn read_page_rows(rows: Vec<Vec<crate::pdf::Word>>) -> Result<Vec<OpenRow>, ReadError> {
    let (date_pattern, time_pattern) = (pattern(r"^(\d\d)/(\d\d)/(\d{4})$"), pattern(r"^\d\d:\d\d$"));
    let mut found: Vec<OpenRow> = Vec::new();
    let mut columns: Option<(f32, f32)> = None;
    let mut is_open = false;
    for words in rows {
        let text = join_words(&words);
        if text.starts_with("Tanggal Transaksi") {
            let find = |title: &str| words.iter().find(|word| word.text == title).map(|word| word.left);
            columns = Some((require(find("ID"))?, require(find("Metode"))?));
            continue;
        }
        if text.contains("E-statement") {
            is_open = false;
            continue;
        }
        let Some((id_left, method_left)) = columns else { continue };
        let rest = if let Some(date) = date_pattern.captures(&words[0].text) {
            let amount = &words[words.len() - 1].text;
            let part = |index: usize| date[index].parse::<u8>().ok();
            found.push(OpenRow {
                date: require(part(1).zip(part(2)).zip(date[3].parse().ok()).and_then(|((day, month), year)| Date::new(year, month, day)))?,
                time: String::new(),
                name: Vec::new(),
                id: String::new(),
                method: Vec::new(),
                amount: require(Money::parse_indonesian(&amount.replace("Rp", "")))?,
                is_coins: !amount.contains("Rp"),
            });
            is_open = true;
            &words[1..words.len().max(2) - 1]
        } else {
            &words[..]
        };
        let Some(row) = found.last_mut().filter(|_| is_open) else { continue };
        let is_time = rest.first().is_some_and(|word| time_pattern.is_match(&word.text));
        if is_time {
            row.time.clone_from(&rest[0].text);
        }
        for word in &rest[usize::from(is_time)..] {
            if word.left < id_left - COLUMN_SLACK {
                row.name.push(word.text.clone());
            } else if word.left < method_left - COLUMN_SLACK {
                row.id.push_str(&word.text);
            } else {
                row.method.push(word.text.clone());
            }
        }
    }
    Ok(found)
}

/// Turns the collected words into a statement row.
fn finish_row(row: OpenRow) -> ParsedLine {
    ParsedLine { time: row.time, external_id: row.id, payment_method: clean_text(&row.method.join(" ")), ..new_line(0, row.date, row.amount, &row.name.join(" "), "GoPay") }
}
