//! Bank Jago: one pocket per file, or one month with every pocket.

use super::{clean_text, find_groups, new_line, pattern, read_date, require};
use crate::pdf::{PdfContent, Word, group_rows, join_words};
use model::{Date, Money, ParsedLine, ParsedPocket, ParsedStatement, ReadError, ReaderKind, StatementTotals, TotalIssue};

/// Vertical distance of words that belong to one printed row.
const ROW_GAP: f32 = 4.6;
/// A row further below than this no longer continues the transaction above it.
const MAX_CONTINUATION_GAP: f32 = 16.0;
/// Words may start slightly left of their column title.
const COLUMN_SLACK: f32 = 3.0;
/// Dates and times sit clearly left of the first text column.
const DATE_COLUMN_MARGIN: f32 = 20.0;
/// Reviving an old pocket adds its balance without a normal incoming row, which breaks the
/// running balance at most twice.
const MAX_BREAKS_WITH_ACTIVATION: usize = 2;
/// Transaction type of a revived pocket.
const ACTIVATION_TYPE: &str = "ACTIVATE";

/// Left edges of the text columns.
struct Columns {
    /// Source or destination.
    source: f32,
    /// Transaction details.
    detail: f32,
    /// Notes.
    note: f32,
}

/// A transaction while its rows are still being collected.
struct OpenRow {
    /// Which pocket it belongs to.
    pocket: usize,
    /// Date.
    date: Date,
    /// Time, printed one row below the date.
    time: String,
    /// Words of the source, detail and note columns.
    parts: [Vec<String>; 3],
    /// Amount.
    amount: Money,
    /// Balance after it.
    balance: Money,
}

/// Reads a Jago statement in either layout, Indonesian or English.
///
/// Rules: a transaction starts with a date and ends with amount and balance. Following rows
/// without a date continue it. In the monthly layout "Previous Balance" opens a new pocket.
pub fn read(pdf: &PdfContent, first_page: &str, reader: ReaderKind) -> Result<ParsedStatement, ReadError> {
    let (owner_name, period_start, mut period_end, mut pockets) = read_header(first_page, reader)?;
    if let Some(printed) = creation_date(&pdf.created_at) && printed >= period_start && printed < period_end {
        // The header may promise the whole month although the file was made earlier.
        period_end = printed;
    }
    let mut rows: Vec<OpenRow> = Vec::new();
    let mut columns: Option<Columns> = None;
    let mut row_above = String::new();
    for page in &pdf.pages {
        let mut is_open = false;
        let mut last_top = 0.0;
        for words in group_rows(page.tight_words(), ROW_GAP) {
            let text = join_words(&words);
            let above = std::mem::replace(&mut row_above, text.clone());
            if reader == ReaderKind::JagoMonthly && read_pocket_header(&text, &above, &mut pockets) {
                is_open = false;
                continue;
            }
            if text.contains("Sumber/Tujuan") || text.contains("Source/Destination") {
                columns = Some(read_columns(&words)?);
                is_open = false;
                continue;
            }
            if is_page_furniture(&text) {
                is_open = false;
                continue;
            }
            let Some(columns) = &columns else { continue };
            let top = words[0].top;
            if let Some(row) = start_row(&words, &text, columns, pockets.len()) {
                rows.push(row);
                is_open = true;
                last_top = top;
                let row = rows.last_mut().ok_or(ReadError::LayoutChanged)?;
                place_words(row, &words[3..words.len() - 2], columns);
            } else if is_open && top - last_top < MAX_CONTINUATION_GAP && let Some(row) = rows.last_mut() {
                last_top = top;
                let is_time = words[0].left < columns.source - DATE_COLUMN_MARGIN && pattern(r"^\d\d[.:]\d\d$").is_match(&words[0].text);
                if is_time {
                    row.time = words[0].text.replace('.', ":");
                }
                place_words(row, &words[usize::from(is_time)..], columns);
            } else {
                is_open = false;
            }
        }
    }
    let lines: Vec<ParsedLine> = rows.into_iter().map(finish_row).collect();
    let issues = verify_balances(&mut pockets, &lines)?;
    Ok(ParsedStatement { reader, template_id: None, owner_name, period_start, period_end, pockets, lines, totals: StatementTotals::default(), issues })
}

/// Reads owner, period and, in the pocket layout, the single pocket.
fn read_header(first_page: &str, reader: ReaderKind) -> Result<(String, Date, Date, Vec<ParsedPocket>), ReadError> {
    if reader == ReaderKind::JagoMonthly {
        let month = find_groups(first_page, r"Monthly Statements - (\w+) (\d{4})")?;
        let start = require(Date::from_parts("1", &month[1], &month[2]))?;
        let owner = find_groups(first_page, r"(?m)^(.+?) / \d{10,}")?;
        return Ok((clean_text(&owner[1]), start, start.last_of_month(), Vec::new()));
    }
    let owner = clean_text(require(first_page.lines().nth(1))?);
    let period = find_groups(first_page, r"(\d\d) (\w{3}) (\d{4}) - (\d\d) (\w{3}) (\d{4})")?;
    let pocket = find_groups(first_page, r"(?m)^(.+) (\d{12})$")?;
    let balance = find_groups(first_page, r"IDR ([\d.,]+)")?;
    let pocket = ParsedPocket {
        number: Some(pocket[2].to_string()),
        label: clean_text(&pocket[1]),
        opening_balance: None,
        closing_balance: Some(require(Money::parse_indonesian(&balance[1]))?),
    };
    Ok((owner, read_date(&period, 1)?, read_date(&period, 4)?, vec![pocket]))
}

/// Reads the summary block above each pocket of the monthly layout.
///
/// Returns true when the row belongs to such a block. Linked wallets have no pocket number.
/// The pocket's name is larger than the balance beside it, so it may land on the row above.
fn read_pocket_header(text: &str, row_above: &str, pockets: &mut Vec<ParsedPocket>) -> bool {
    let last_amount = || text.split_whitespace().last().and_then(Money::parse_indonesian);
    if let Some((label, _)) = text.split_once("Previous Balance") && let Some(opening) = last_amount() {
        let label = clean_text(if label.trim().is_empty() { row_above } else { label });
        pockets.push(ParsedPocket { number: None, label, opening_balance: Some(opening), closing_balance: None });
        return true;
    }
    let Some(pocket) = pockets.last_mut().filter(|pocket| pocket.closing_balance.is_none()) else { return false };
    let mut is_header = text.contains("Total Incoming") || text.contains("Total Outgoing");
    if let Some(number) = pattern(r"Pocket ID (\d+)").captures(text) {
        pocket.number = Some(number[1].to_string());
        is_header = true;
    }
    if text.contains("Closing Balance") {
        pocket.closing_balance = last_amount();
        is_header = true;
    }
    is_header
}

/// Finds where each text column starts. (FSD 3.2, `map_columns`)
fn read_columns(words: &[Word]) -> Result<Columns, ReadError> {
    let find = |titles: &[&str]| words.iter().find(|word| titles.iter().any(|title| word.text.starts_with(title))).map(|word| word.left);
    Ok(Columns {
        source: require(find(&["Sumber/", "Source/", "WaktuSumber"]))?,
        detail: require(find(&["Rincian", "Transaction"]))?,
        note: require(find(&["Catatan", "Notes"]))?,
    })
}

/// Tells whether a row is a footer or disclaimer.
fn is_page_furniture(text: &str) -> bool {
    text.contains("PT Bank Jago") || text.contains("www.jago") || text.starts_with("Info Penting") || text.starts_with("DISCLAIMER")
}

/// Starts a transaction when the row has a date in front and amount plus balance at the end.
fn start_row(words: &[Word], text: &str, columns: &Columns, pocket_count: usize) -> Option<OpenRow> {
    let date = pattern(r"^(\d\d) ([A-Z][a-z]{2}) (20\d\d)\b").captures(text)?;
    if words.len() < 5 || pocket_count == 0 || words[0].left >= columns.source - DATE_COLUMN_MARGIN {
        return None;
    }
    Some(OpenRow {
        pocket: pocket_count - 1,
        date: Date::from_parts(&date[1], &date[2], &date[3])?,
        time: String::new(),
        parts: Default::default(),
        amount: Money::parse_indonesian(&words[words.len() - 2].text)?,
        balance: Money::parse_indonesian(&words[words.len() - 1].text)?,
    })
}

/// Sorts words into the source, detail and note columns.
fn place_words(row: &mut OpenRow, words: &[Word], columns: &Columns) {
    for word in words {
        let column = if word.left < columns.detail - COLUMN_SLACK { 0 } else if word.left < columns.note - COLUMN_SLACK { 1 } else { 2 };
        row.parts[column].push(word.text.clone());
    }
}

/// Turns the collected words into a statement row. The bank's reference behind the type is dropped.
fn finish_row(row: OpenRow) -> ParsedLine {
    let [source, detail, note] = row.parts.map(|words| words.join(" "));
    let line_type = pattern(r"(ID#|#ID).*").replace(&detail, "").into_owned();
    ParsedLine { time: row.time, note: clean_text(&note), balance_after: Some(row.balance), ..new_line(row.pocket, row.date, row.amount, &source, &line_type) }
}

/// Checks that the balances of each pocket connect down to the printed closing balance.
///
/// Also fills in the opening balance of the pocket layout, which does not print one.
fn verify_balances(pockets: &mut [ParsedPocket], lines: &[ParsedLine]) -> Result<Vec<TotalIssue>, ReadError> {
    let mut issues = Vec::new();
    for (index, pocket) in pockets.iter_mut().enumerate() {
        let rows: Vec<&ParsedLine> = lines.iter().filter(|line| line.pocket == index).collect();
        let closing = require(pocket.closing_balance)?;
        let first_opening = rows.first().and_then(|line| line.balance_after.map(|balance| balance - line.amount));
        let mut balance = *pocket.opening_balance.get_or_insert(first_opening.unwrap_or(closing));
        let mut breaks = 0;
        for line in &rows {
            let printed = line.balance_after.unwrap_or(balance);
            breaks += usize::from(balance + line.amount != printed);
            balance = printed;
        }
        let activated: Money = rows.iter().filter(|line| line.line_type.starts_with(ACTIVATION_TYPE)).map(|line| line.amount).sum();
        let allowed_breaks = if activated == Money::ZERO { 0 } else { MAX_BREAKS_WITH_ACTIVATION };
        if breaks > allowed_breaks {
            issues.push(TotalIssue::BrokenBalance { label: pocket.label.clone(), rows: breaks });
        }
        if (closing - balance).abs() > activated.abs() {
            issues.push(TotalIssue::TotalMismatch { label: pocket.label.clone(), difference: closing - balance });
        }
    }
    Ok(issues)
}

/// Reads the day a PDF was made from its metadata.
fn creation_date(created_at: &str) -> Option<Date> {
    let digits: String = created_at.trim_start_matches("D:").chars().take(8).collect();
    let part = |from: usize, to: usize| digits.get(from..to);
    Date::new(part(0, 4)?.parse().ok()?, part(4, 6)?.parse().ok()?, part(6, 8)?.parse().ok()?)
}
