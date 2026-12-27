//! Bank Mandiri savings.

use super::{clean_text, find_groups, mask_card_numbers, new_line, pattern, read_date, require};
use crate::pdf::{Page, PdfContent, Word};
use model::{Date, Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};

/// Row numbers are printed left of this edge.
const ROW_NUMBER_EDGE: f32 = 45.0;
/// Row numbers end at least this far left of the remarks column.
const ROW_NUMBER_MARGIN: f32 = 60.0;
/// Footers start left of this edge.
const FOOTER_EDGE: f32 = 40.0;
/// Rows never start closer to the column titles than this.
const MIN_TABLE_HEIGHT: f32 = 20.0;
/// Amount and balance of one row sit at almost the same height.
const SAME_ROW_GAP: f32 = 3.0;

/// A transaction while its words are still being collected.
struct OpenRow {
    /// Height of the amount, the anchor of the row.
    top: f32,
    /// Amount.
    amount: Money,
    /// Balance after it.
    balance: Money,
    /// Words of the remarks column.
    remarks: Vec<String>,
    /// Words of the date column.
    dates: Vec<String>,
}

/// Reads a Mandiri savings statement.
///
/// Why anchored on amounts: remarks take one to four rows and are centred around the amount,
/// so each word belongs to the amount nearest in height.
pub fn read(pdf: &PdfContent) -> Result<ParsedStatement, ReadError> {
    let text = pdf.pages.iter().map(Page::text).collect::<Vec<_>>().join("\n");
    let mut rows = Vec::new();
    for page in &pdf.pages {
        rows.extend(read_page_rows(&page.words())?);
    }
    let number = find_groups(&text, r"Account Number\s*:\s*(\d+)")?[1].to_string();
    let owner = find_groups(&text, r"Nama/Name\s*:\s*(.+?)\s+Periode")?;
    let period = find_groups(&text, r"Period\s*:\s*(\d\d) (\w{3}) (\d{4}) - (\d\d) (\w{3}) (\d{4})")?;
    let opening = read_total(&text, "Initial Balance")?;
    let closing = read_total(&text, "Closing Balance")?;
    let incoming = read_total(&text, "Incoming Transactions")?;
    let lines = rows.iter().map(finish_row).collect::<Result<Vec<_>, _>>()?;
    let label = "Mandiri".to_string();
    let issues = verify_totals(&label, &lines, opening, closing, incoming);
    Ok(ParsedStatement {
        reader: ReaderKind::Mandiri,
        template_id: None,
        owner_name: clean_text(&owner[1]),
        period_start: read_date(&period, 1)?,
        period_end: read_date(&period, 4)?,
        pockets: vec![ParsedPocket { number: Some(number), label, opening_balance: Some(opening), closing_balance: Some(closing) }],
        lines,
        totals: StatementTotals::default(),
        issues,
    })
}

/// Reads one printed total.
fn read_total(text: &str, label: &str) -> Result<Money, ReadError> {
    let groups = find_groups(text, &format!(r"{label}.*?:\s*[+-]?\s*([\d.]+,\d\d)"))?;
    require(Money::parse_indonesian(&groups[1]))
}

/// Collects the transactions of one page. A page without a table gives none.
fn read_page_rows(words: &[Word]) -> Result<Vec<OpenRow>, ReadError> {
    let Some(title) = words.iter().find(|word| word.text == "Remarks") else { return Ok(Vec::new()) };
    let (table_top, remarks_left) = (title.bottom, title.left);
    let (signed, plain, digits) = (pattern(r"^[+-][\d.]+,\d\d$"), pattern(r"^-?[\d.]+,\d\d$"), pattern(r"^\d+$"));
    let amounts: Vec<&Word> = words.iter().filter(|word| word.top > table_top && signed.is_match(&word.text)).collect();
    let mut rows = Vec::new();
    for amount in &amounts {
        let balance = words.iter().find(|word| (word.top - amount.top).abs() < SAME_ROW_GAP && word.left > amount.right && plain.is_match(&word.text));
        rows.push(OpenRow {
            top: amount.top,
            amount: require(Money::parse_indonesian(&amount.text))?,
            balance: require(balance.and_then(|word| Money::parse_indonesian(&word.text)))?,
            remarks: Vec::new(),
            dates: Vec::new(),
        });
    }
    let amounts_left = amounts.iter().map(|word| word.left).fold(f32::INFINITY, f32::min);
    let is_footer = |word: &&Word| matches!(word.text.as_str(), "ini" | "Disclaimer") || (word.text == "PT" && word.left < FOOTER_EDGE);
    let table_end = words.iter().filter(|word| word.top > table_top + MIN_TABLE_HEIGHT).filter(is_footer).map(|word| word.top).fold(f32::INFINITY, f32::min);
    let mut body: Vec<&Word> = words.iter().filter(|word| word.top > table_top + 2.0 && word.top < table_end).collect();
    body.sort_by(|a, b| a.top.round().total_cmp(&b.top.round()).then(a.left.total_cmp(&b.left)));
    for word in body {
        let nearest = rows.iter_mut().min_by(|a, b| (a.top - word.top).abs().total_cmp(&(b.top - word.top).abs()));
        let Some(row) = nearest else { break };
        let is_row_number = word.left < ROW_NUMBER_EDGE && word.right < remarks_left - ROW_NUMBER_MARGIN && digits.is_match(&word.text);
        if word.left >= remarks_left - SAME_ROW_GAP {
            if word.right < amounts_left - 2.0 {
                row.remarks.push(word.text.clone());
            }
        } else if !is_row_number {
            row.dates.push(word.text.clone());
        }
    }
    Ok(rows)
}

/// Turns the collected words into a statement row.
fn finish_row(row: &OpenRow) -> Result<ParsedLine, ReadError> {
    let dates = row.dates.join(" ");
    let date = find_groups(&dates, r"(\d\d) (\w{3}) (20\d\d)")?;
    let time = find_groups(&dates, r"\d\d:\d\d")?[0].to_string();
    let date: Date = read_date(&date, 1)?;
    Ok(ParsedLine { time, balance_after: Some(row.balance), ..new_line(0, date, row.amount, &mask_card_numbers(&row.remarks.join(" ")), "Mandiri") })
}

/// Checks running balance, closing balance and total incoming money.
fn verify_totals(label: &str, lines: &[ParsedLine], opening: Money, closing: Money, incoming: Money) -> Vec<TotalIssue> {
    let mut issues = Vec::new();
    let mut balance = opening;
    let mut breaks = 0;
    for line in lines {
        balance += line.amount;
        breaks += usize::from(Some(balance) != line.balance_after);
    }
    if breaks > 0 {
        issues.push(TotalIssue::BrokenBalance { label: label.to_string(), rows: breaks });
    }
    let read_incoming: Money = lines.iter().map(|line| line.amount).filter(|amount| *amount > Money::ZERO).sum();
    for difference in [closing - balance, incoming - read_incoming] {
        if difference != Money::ZERO {
            issues.push(TotalIssue::TotalMismatch { label: label.to_string(), difference });
        }
    }
    issues
}
